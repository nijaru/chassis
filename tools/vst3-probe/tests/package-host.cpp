// A standalone SDK host: no Rust object files, helper entry points or installed SDK.
#include "host-fixtures.hpp"
#include <cstdio>
#include <cstdlib>
#include <fstream>
#include <iterator>
#include <string>
#include <type_traits>
#include <vector>
#ifdef __APPLE__
#include <CoreFoundation/CoreFoundation.h>
#else
#include <dlfcn.h>
#endif

#define REQUIRE(test) do { if (!(test)) { \
    std::fprintf(stderr, "package host line %d: %s\n", __LINE__, #test); std::exit(1); \
} } while (false)

namespace {
std::vector<std::uint8_t> readFile(const std::string& path) {
    std::ifstream file(path, std::ios::binary);
    REQUIRE(file.good());
    std::vector<std::uint8_t> bytes(std::istreambuf_iterator<char>{file}, {});
    REQUIRE(!bytes.empty());
    return bytes;
}

struct Module {
#ifdef __APPLE__
    CFBundleRef bundle;
    explicit Module(const char* path) {
        const auto url = CFURLCreateFromFileSystemRepresentation(nullptr,
            reinterpret_cast<const UInt8*>(path), std::strlen(path), true);
        REQUIRE(url);
        bundle = CFBundleCreate(nullptr, url);
        CFRelease(url);
        REQUIRE(bundle && CFBundleLoadExecutable(bundle));
        const auto enter = reinterpret_cast<bool (*)(CFBundleRef)>(symbol("bundleEntry"));
        REQUIRE(enter(bundle));
    }
    void* symbol(const char* name) const {
        const auto key = CFStringCreateWithCString(nullptr, name, kCFStringEncodingASCII);
        auto* ptr = CFBundleGetFunctionPointerForName(bundle, key);
        CFRelease(key);
        REQUIRE(ptr);
        return ptr;
    }
    void close() {
        REQUIRE(reinterpret_cast<bool (*)()>(symbol("bundleExit"))());
        CFBundleUnloadExecutable(bundle);
        REQUIRE(!CFBundleIsExecutableLoaded(bundle));
        CFRelease(bundle);
    }
#else
    void* handle;
    explicit Module(const char* path) : handle(dlopen(path, RTLD_NOW | RTLD_LOCAL)) {
        REQUIRE(handle);
        REQUIRE(reinterpret_cast<bool (*)(void*)>(symbol("ModuleEntry"))(handle));
    }
    void* symbol(const char* name) const {
        auto* ptr = dlsym(handle, name);
        REQUIRE(ptr);
        return ptr;
    }
    void close() {
        REQUIRE(reinterpret_cast<bool (*)()>(symbol("ModuleExit"))());
        REQUIRE(dlclose(handle) == 0);
    }
#endif
};

// A stream callback can synchronously reenter the same object. It must not
// acquire an alias to the live runtime, deadlock, or disrupt the outer write.
class ReentrantStream final : public Loan<IBStream> {
public:
    explicit ReentrantStream(IComponent* component) : component(component) {}
    bool checked = false;
private:
    IComponent* component;
    tresult PLUGIN_API write(void*, int32 size, int32* count) override {
        Stream nested;
        REQUIRE(component->getState(&nested) == kResultFalse);
        checked = true;
        if (count) *count = size;
        return kResultOk;
    }
    tresult PLUGIN_API read(void*, int32, int32*) override { return kNotImplemented; }
    tresult PLUGIN_API seek(int64, int32, int64*) override { return kNotImplemented; }
    tresult PLUGIN_API tell(int64*) override { return kNotImplemented; }
};

void checkFullBlock(IAudioProcessor& audio, bool sidechain = false) {
    constexpr int32 count = 8192;
    std::array<double, count> left{}, right{}, wetLeft{}, wetRight{};
    left.fill(0.125);
    right.fill(-0.75);
    double* in[]{left.data(), right.data()};
    double* out[]{wetLeft.data(), wetRight.data()};
    AudioBusBuffers inputs[2]{}, output{};
    double* aux[]{nullptr, nullptr};
    inputs[0].numChannels = inputs[1].numChannels = output.numChannels = 2;
    inputs[0].channelBuffers64 = in;
    inputs[1].channelBuffers64 = aux;
    output.channelBuffers64 = out;
    ProcessData block;
    block.processMode = kOffline;
    block.symbolicSampleSize = kSample64;
    block.numSamples = count;
    block.numInputs = 2;
    block.numOutputs = 1;
    block.inputs = inputs;
    block.outputs = &output;
    if (sidechain) {
        REQUIRE(audio.process(block) == kInvalidArgument);
        aux[0] = wetLeft.data(); // Side input may not alias main output.
        aux[1] = left.data();
        REQUIRE(audio.process(block) == kInvalidArgument);
        aux[0] = right.data();
    }
    REQUIRE(audio.process(block) == kResultOk);
    REQUIRE(output.silenceFlags == 0);
    for (int i=0; i<count; ++i) {
        REQUIRE(wetLeft[i] == 0.0625 && wetRight[i] == -0.375);
        REQUIRE(left[i] == 0.125 && right[i] == -0.75);
    }
    left.fill(0);
    REQUIRE(audio.process(block) == kResultOk && output.silenceFlags == 1);
    right.fill(0);
    REQUIRE(audio.process(block) == kResultOk && output.silenceFlags == 3);
}

struct Instance {
    IComponent* component;
    IAudioProcessor* audio;
    int32 mode, format, inputCount;
    explicit Instance(IPluginFactory& factory, const PClassInfo& effect, int32 format = kSample64,
                      int32 mode = kOffline, int32 inputCount = 2)
        : mode(mode), format(format), inputCount(inputCount) {
        void* ptr = nullptr;
        REQUIRE(factory.createInstance(effect.cid, INLINE_UID_OF(IComponent), &ptr) == kResultOk && ptr);
        component = static_cast<IComponent*>(ptr);
        REQUIRE(component->initialize(&factory) == kResultOk);
        REQUIRE(component->queryInterface(INLINE_UID_OF(IAudioProcessor), &ptr) == kResultOk && ptr);
        audio = static_cast<IAudioProcessor*>(ptr);
        REQUIRE(component->getBusCount(kAudio, kInput) == inputCount);
        REQUIRE(component->getBusCount(kAudio, kOutput) == 1);
        BusInfo info{};
        if (inputCount == 2) {
            REQUIRE(component->getBusInfo(kAudio, kInput, 1, info) == kResultOk);
            REQUIRE(info.busType == kAux && info.channelCount == 2 && !(info.flags & BusInfo::kDefaultActive));
            REQUIRE(component->activateBus(kAudio, kInput, 1, true) == kResultOk);
            REQUIRE(component->activateBus(kAudio, kInput, 1, false) == kResultOk);
        } else {
            REQUIRE(component->getBusInfo(kAudio, kInput, 1, info) == kInvalidArgument);
            REQUIRE(component->activateBus(kAudio, kInput, 1, true) == kInvalidArgument);
        }
        for (auto direction : {kInput, kOutput}) {
            REQUIRE(component->getBusInfo(kAudio, direction, 0, info) == kResultOk);
            REQUIRE(info.busType == kMain && info.channelCount == 2);
            REQUIRE(component->activateBus(kAudio, direction, 0, true) == kResultOk);
        }
        SpeakerArrangement inputs[]{SpeakerArr::kStereo, SpeakerArr::kStereo};
        SpeakerArrangement output = SpeakerArr::kStereo;
        REQUIRE(audio->setBusArrangements(inputs, inputCount, &output, 1) == kResultOk);
        REQUIRE(component->setActive(true) != kResultOk);
        REQUIRE(audio->canProcessSampleSize(format) == kResultOk);
        REQUIRE(audio->canProcessSampleSize(-1) != kResultOk);
        ProcessSetup setup{mode, format, 8193, 48000.0};
        REQUIRE(audio->setupProcessing(setup) != kResultOk);
        configure(mode);
    }
    void configure(int32 next) {
        ProcessSetup setup{next, format, 8192, 48000.0};
        REQUIRE(audio->setupProcessing(setup) == kResultOk);
        mode = next;
        setup.processMode = -1;
        REQUIRE(audio->setupProcessing(setup) != kResultOk);
    }
    void start() {
        REQUIRE(component->setActive(true) == kResultOk);
        REQUIRE(audio->setProcessing(true) == kResultOk);
    }
    void stop() {
        REQUIRE(audio->setProcessing(false) == kResultOk);
        REQUIRE(component->setActive(false) == kResultOk);
    }
    void release() {
        REQUIRE(component->terminate() == kResultOk);
        REQUIRE(audio->release() == 1);
        REQUIRE(component->release() == 0);
    }
};

} // namespace

#include "precision-cases.hpp"

int main(int argc, char** argv) {
    REQUIRE(argc == 4);
    const bool gain = std::strcmp(argv[3], "gain") == 0;
    REQUIRE(gain || std::strcmp(argv[3], "trim") == 0);
    const std::string root = std::string(argv[2]) + "/";
    const auto initial = readFile(root + "initial.chss");
    const auto expected = readFile(root + "expected.chss");
    Module module(argv[1]);
    auto* factory = reinterpret_cast<IPluginFactory* (*)()>(module.symbol("GetPluginFactory"))();
    REQUIRE(factory && factory->countClasses() == 2);
    PFactoryInfo metadata{};
    REQUIRE(factory->getFactoryInfo(&metadata) == kResultOk && metadata.vendor[0]);
    PClassInfo effect{}, editor{};
    REQUIRE(factory->getClassInfo(0, &effect) == kResultOk);
    REQUIRE(factory->getClassInfo(1, &editor) == kResultOk);
    REQUIRE(std::strcmp(effect.category, kVstAudioEffectClass) == 0);
    REQUIRE(std::strcmp(editor.category, kVstComponentControllerClass) == 0);
    TUID unknown{};
    void* ptr = factory;
    REQUIRE(factory->createInstance(unknown, INLINE_UID_OF(IComponent), &ptr) != kResultOk && !ptr);
    ptr = factory;
    REQUIRE(factory->createInstance(effect.cid, INLINE_UID_OF(IEditController), &ptr) != kResultOk && !ptr);
    REQUIRE(std::strcmp(effect.name, gain ? "Stereo Gain" : "Chassis Trim") == 0);
    Instance a(*factory, effect, kSample64, kOffline, gain ? 1 : 2);
    TUID controllerID{};
    REQUIRE(a.component->getControllerClassId(controllerID) == kResultOk);
    REQUIRE(std::memcmp(controllerID, editor.cid, sizeof(TUID)) == 0);
    REQUIRE(factory->createInstance(controllerID, INLINE_UID_OF(IEditController), &ptr) == kResultOk && ptr);
    auto* controller = static_cast<IEditController*>(ptr);
    REQUIRE(controller->initialize(factory) == kResultOk);
    if (gain) {
        a.release();
        ParameterInfo level{};
        REQUIRE(controller->getParameterCount() == 1);
        REQUIRE(controller->getParameterInfo(0, level) == kResultOk);
        REQUIRE(level.id == 77 && level.stepCount == 0 && level.defaultNormalizedValue == 1);
        REQUIRE((level.flags & ParameterInfo::kCanAutomate) && !(level.flags & ParameterInfo::kIsBypass));
        ParameterInfo missing{};
        REQUIRE(controller->getParameterInfo(1, missing) == kInvalidArgument);
        REQUIRE(controller->normalizedParamToPlain(level.id, 0.3) == 0.3);
        REQUIRE(controller->plainParamToNormalized(level.id, 0.3) == 0.3);
        REQUIRE(controller->setParamNormalized(7003, 1) == kInvalidArgument);
        for (int32 mode : {kOffline, kRealtime, kPrefetch}) {
            gainCases<float>(*factory, effect, *controller, level.id, mode, root);
            gainCases<double>(*factory, effect, *controller, level.id, mode, root);
        }
        REQUIRE(controller->terminate() == kResultOk && controller->release() == 0);
        REQUIRE(factory->release() == 0);
        module.close();
        std::puts("Stereo Gain: main-only, linear automation, direct state and recall passed");
        return 0;
    }
    Instance b(*factory, effect);
    ParameterInfo trim{}, bypass{};
    REQUIRE(controller->getParameterCount() == 2 && controller->getParameterInfo(0, trim) == kResultOk);
    REQUIRE(controller->getParameterInfo(1, bypass) == kResultOk && bypass.id != trim.id);
    REQUIRE(trim.id == 7002 && bypass.id == 7003);
    REQUIRE(bypass.stepCount == 1 && (bypass.flags & ParameterInfo::kIsBypass));
    REQUIRE((bypass.flags & ParameterInfo::kCanAutomate) && bypass.defaultNormalizedValue == 0.0);
    REQUIRE(controller->setParamNormalized(bypass.id, 0.5) == kResultOk);
    REQUIRE(controller->getParamNormalized(bypass.id) == 1.0);
    // A host can initialize the same COM objects again after termination.
    REQUIRE(controller->terminate() == kResultOk);
    REQUIRE(controller->initialize(factory) == kResultOk);
    REQUIRE(controller->getParamNormalized(bypass.id) == 0.0);
    restore(b, initial);
    REQUIRE(b.component->activateBus(kAudio, kInput, 0, false) == kResultOk);
    REQUIRE(b.component->terminate() == kResultOk);
    REQUIRE(b.component->initialize(factory) == kResultOk);
    REQUIRE(b.component->setActive(true) != kResultOk); // Old setup expired.
    REQUIRE(b.component->setActive(false) == kResultOk);
    b.configure(kOffline); // checkFullBlock below requires default trim and buses.
    Stream saved;
    REQUIRE(saved.load(initial.data(), initial.size()));
    REQUIRE(a.component->setState(&saved) == kResultOk);
    saved.rewind();
    REQUIRE(controller->setComponentState(&saved) == kResultOk);
    REQUIRE(controller->getParamNormalized(bypass.id) == 0.0);
    const double position = controller->getParamNormalized(trim.id);
    REQUIRE(position == std::sqrt(0.3) && position * position != 0.3);
    REQUIRE(controller->plainParamToNormalized(trim.id, 0.3) == position);
    REQUIRE(controller->normalizedParamToPlain(trim.id, 0.5) == 0.25);
    ReentrantStream reentrant(a.component);
    REQUIRE(a.component->getState(&reentrant) == kResultOk && reentrant.checked);
    a.start();
    b.start();
    checkFullBlock(*b.audio);
    // A disabled trailing bus can be omitted entirely.
    REQUIRE(render<1>(*a.audio, nullptr, {0.3,0.3,0.3,0.3}, 0));
    saved.rewind();
    REQUIRE(a.component->setState(&saved) == kResultOk);
    // A bypass-only block must not discard the restored trim ramp anchor.
    Changes bypassOnly(bypass.id, 0.0, 0);
    REQUIRE(render<2>(*a.audio, &bypassOnly, {0.3,0.3,0.3,0.3}, 0));
    Stream preserved;
    REQUIRE(a.component->getState(&preserved) == kResultOk && preserved.matches(initial.data(), initial.size()));
    Changes bad(trim.id, 1.1);
    REQUIRE(render<2>(*a.audio, &bad, {1,1,1,1}, 0, kInvalidArgument));
    Changes changes(trim.id, 0.5);
    REQUIRE(render<2>(*a.audio, &changes, ramp(position, 0.5), 4e-16));
    REQUIRE(render<2>(*b.audio, nullptr, {0.5,0.5,0.5,0.5}, 0));
    a.stop();
    b.stop();
    REQUIRE(b.component->activateBus(kAudio, kInput, 1, true) == kResultOk);
    b.start();
    REQUIRE(render<1>(*b.audio, nullptr, {1,1,1,1}, 0, kInvalidArgument));
    checkFullBlock(*b.audio, true);
    b.stop();
    Stream written;
    REQUIRE(a.component->getState(&written) == kResultOk && written.matches(expected.data(), expected.size()));
    a.release();
    b.release();
    Instance reopened(*factory, effect);
    written.rewind();
    REQUIRE(reopened.component->setState(&written) == kResultOk);
    written.rewind();
    REQUIRE(controller->setComponentState(&written) == kResultOk);
    REQUIRE(controller->getParamNormalized(trim.id) == 0.5);
    Stream truncated;
    REQUIRE(truncated.load(initial.data(), initial.size() - 1));
    REQUIRE(reopened.component->setState(&truncated) != kResultOk);
    truncated.rewind();
    REQUIRE(controller->setComponentState(&truncated) != kResultOk);
    REQUIRE(controller->getParamNormalized(trim.id) == 0.5);
    reopened.start();
    REQUIRE(render<2>(*reopened.audio, nullptr, {0.25,0.25,0.25,0.25}, 0));
    reopened.stop();
    reopened.release();
    for (int32 mode : {kOffline, kRealtime, kPrefetch}) {
        precisionCases<float>(*factory, effect, trim.id, root, initial, *controller, bypass.id, mode);
        precisionCases<double>(*factory, effect, trim.id, root, initial, *controller, bypass.id, mode);
    }
    REQUIRE(controller->terminate() == kResultOk && controller->release() == 0);
    REQUIRE(factory->release() == 0);
    module.close();
    std::puts("VST3 module: factory, stereo, automation, fresh recall and unload passed");
}
