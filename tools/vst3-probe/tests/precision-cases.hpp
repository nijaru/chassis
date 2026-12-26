// Standalone package host checks. Input, reference renders and block schedules
// come from the direct driver, never from calls into the module under test.
#pragma once

namespace {
template<typename S>
constexpr int32 formatOf = std::is_same_v<S, float> ? kSample32 : kSample64;

template<typename S>
using Stereo = std::array<std::array<S, 16>, 2>;

template<typename S>
void stereoBus(AudioBusBuffers& bus, S** slots) {
    bus.numChannels = 2;
    if constexpr (std::is_same_v<S, float>) bus.channelBuffers32 = slots;
    else bus.channelBuffers64 = slots;
}

template<typename S>
void processBlock(IAudioProcessor& audio, const Stereo<S>& dry, const Stereo<S>& expected,
                  bool inPlace, int32 start, int32 count, IParameterChanges* changes,
                  tresult status = kResultOk) {
    REQUIRE(start >= 0 && count > 0 && count <= 16 - start);
    auto source = dry;
    Stereo<S> destination{};
    auto& result = inPlace ? source : destination;
    S* in[]{source[0].data() + start, source[1].data() + start};
    S* out[]{result[0].data() + start, result[1].data() + start};
    S* inactive[]{nullptr, nullptr};
    AudioBusBuffers inputs[2]{}, output{};
    stereoBus(inputs[0], in);
    stereoBus(inputs[1], inactive);
    stereoBus(output, out);
    output.silenceFlags = 3;
    ProcessData block;
    block.processMode = kOffline;
    block.symbolicSampleSize = formatOf<S>;
    block.numSamples = count;
    block.numInputs = 2;
    block.numOutputs = 1;
    block.inputs = inputs;
    block.outputs = &output;
    block.inputParameterChanges = changes;
    REQUIRE(audio.process(block) == status);
    REQUIRE(output.silenceFlags == (status == kResultOk ? 0u : 3u));
    if (!inPlace) REQUIRE(source == dry);
    for (int c = 0; c < 2; ++c) {
        for (int i = 0; i < 16; ++i) {
            const bool written = status == kResultOk && i >= start && i < start + count;
            const S want = written ? expected[c][i] : (inPlace ? dry[c][i] : S{});
            REQUIRE(std::memcmp(&result[c][i], &want, sizeof(S)) == 0);
        }
    }
}

struct Segment {
    int32 count, offset;
    double endpoint;
};

void restore(Instance& instance, const std::vector<std::uint8_t>& bytes) {
    Stream stream;
    REQUIRE(stream.load(bytes.data(), bytes.size()));
    REQUIRE(instance.component->setState(&stream) == kResultOk);
}

class Pair final : public Loan<IParameterChanges> {
public:
    Pair(Queue& trim, Queue& bypass, bool reverse) : queues{&trim, &bypass} {
        if (reverse) std::swap(queues[0], queues[1]);
    }
private:
    int32 PLUGIN_API getParameterCount() override { return 2; }
    IParamValueQueue* PLUGIN_API getParameterData(int32 index) override {
        return index >= 0 && index < 2 ? queues[index] : nullptr;
    }
    IParamValueQueue* PLUGIN_API addParameterData(const ParamID&, int32&) override { return nullptr; }
    Queue* queues[2];
};

template<typename S>
tresult flush(Instance& instance, IParameterChanges& changes, bool descriptors, int32 count = 0) {
    ProcessData block;
    block.processMode = kOffline;
    block.symbolicSampleSize = formatOf<S>;
    block.numSamples = count;
    block.inputParameterChanges = &changes;
    AudioBusBuffers inputs[2]{}, output{};
    output.silenceFlags = 3;
    if (descriptors) {
        block.numInputs = 2;
        block.numOutputs = 1;
        block.inputs = inputs;
        block.outputs = &output;
    }
    const auto result = instance.audio->process(block);
    REQUIRE(output.silenceFlags == 3);
    return result;
}

template<typename S>
void precisionCases(IPluginFactory& factory, const PClassInfo& effect, ParamID trim,
                    const std::string& root, const std::vector<std::uint8_t>& initial,
                    IEditController& controller, ParamID bypass) {
    const auto before = readFile(root + "ramp.chss");
    const auto after = readFile(root + "held.chss");
    std::ifstream file(root + (formatOf<S> == kSample32 ? "single.txt" : "double.txt"));
    Stereo<S> dry{}, rounded{}, ramped{}, held{}, mixed{};
    for (auto* block : {&dry, &rounded, &ramped, &held, &mixed}) {
        for (auto& channel : *block) {
            for (auto& sample : channel) REQUIRE(file >> sample);
        }
    }
    // Dry 3/16 at plain 0.3 distinguishes f32 coefficient rounding from
    // double multiplication followed by a cast. The shared ramp alone cannot.
    if constexpr (std::is_same_v<S, float>) {
        REQUIRE(rounded[0][2] != static_cast<float>(dry[0][2] * 0.3));
    }
    for (int schedule = 0; schedule < 2; ++schedule) {
        int count = 0;
        REQUIRE((file >> count) && count > 0 && count <= 16);
        std::vector<Segment> segments(count);
        for (auto& segment : segments) {
            REQUIRE(file >> segment.count >> segment.offset >> segment.endpoint);
        }
        for (bool inPlace : {false, true}) {
            Instance instance(factory, effect, formatOf<S>);
            restore(instance, initial);
            instance.start();
            // Supply valid slots of the wrong negotiated type, not a mistagged union.
            using Other = std::conditional_t<std::is_same_v<S, float>, double, float>;
            Stereo<Other> wrong{};
            wrong[0].fill(1);
            wrong[1].fill(-1);
            Changes rejected(trim, 1.0);
            processBlock(*instance.audio, wrong, wrong, inPlace, 0, 4, &rejected, kInvalidArgument);
            processBlock(*instance.audio, dry, rounded, inPlace, 0, 16, nullptr);
            instance.stop();
            restore(instance, before);
            instance.start();
            int32 start = 0;
            for (const auto& segment : segments) {
                Changes changes(trim, segment.endpoint, segment.offset);
                processBlock(*instance.audio, dry, ramped, inPlace, start, segment.count,
                             segment.offset < 0 ? nullptr : &changes);
                start += segment.count;
            }
            REQUIRE(start == 16);
            instance.stop();
            Stream saved;
            REQUIRE(instance.component->getState(&saved) == kResultOk);
            REQUIRE(saved.matches(after.data(), after.size()));
            instance.release();
            Instance fresh(factory, effect, formatOf<S>);
            saved.rewind();
            REQUIRE(fresh.component->setState(&saved) == kResultOk);
            fresh.start();
            processBlock(*fresh.audio, dry, held, inPlace, 0, 16, nullptr);
            fresh.stop();
            fresh.release();
        }
    }
    const auto flushed = readFile(root + "flushed.chss");
    const auto bypassed = readFile(root + "bypassed.chss");
    for (bool reverse : {false, true}) {
        Instance instance(factory, effect, formatOf<S>);
        instance.start();
        REQUIRE(controller.setParamNormalized(bypass, 0) == kResultOk);
        Queue low(trim, 0.25, 0), on(bypass, 1, 0);
        Pair setup(low, on, reverse);
        REQUIRE(flush<S>(instance, setup, reverse) == kResultOk);
        REQUIRE(controller.getParamNormalized(bypass) == 0); // No processor-to-controller echo.
        Queue bad(bypass, 2, 0), high(trim, 1, 0), late(bypass, 0, 1);
        Pair invalid(high, bad, reverse), duplicate(high, low, reverse), delayed(high, late, reverse);
        REQUIRE(flush<S>(instance, invalid, reverse) == kInvalidArgument);
        REQUIRE(flush<S>(instance, duplicate, reverse) == kInvalidArgument);
        REQUIRE(flush<S>(instance, delayed, reverse) == kInvalidArgument);
        processBlock(*instance.audio, dry, dry, reverse, 0, 4, &invalid, kInvalidArgument);
        Stream current;
        REQUIRE(instance.component->getState(&current) == kResultOk);
        REQUIRE(current.matches(flushed.data(), flushed.size()));

        // Unbypass at the first ramp endpoint, then bypass mid-ramp. Trim
        // must reach 0.75 even though the last eleven frames sound dry.
        Queue mid(trim, 0.5, 3), off(bypass, 0, 3), end(trim, 0.75, 3), again(bypass, 1, 1);
        Pair first(mid, off, reverse), second(end, again, reverse);
        processBlock(*instance.audio, dry, mixed, reverse, 0, 4, &first);
        processBlock(*instance.audio, dry, mixed, reverse, 4, 4, &second);
        processBlock(*instance.audio, dry, mixed, reverse, 8, 8, nullptr);
        instance.stop();
        Stream saved;
        REQUIRE(instance.component->getState(&saved) == kResultOk);
        REQUIRE(saved.matches(bypassed.data(), bypassed.size()));
        instance.release();

        Instance reopened(factory, effect, formatOf<S>);
        saved.rewind();
        REQUIRE(reopened.component->setState(&saved) == kResultOk);
        saved.rewind();
        REQUIRE(controller.setComponentState(&saved) == kResultOk);
        REQUIRE(controller.getParamNormalized(bypass) == 1 && controller.getParamNormalized(trim) == 0.75);
        REQUIRE(controller.setParamNormalized(bypass, 0) == kResultOk);
        reopened.start();
        processBlock(*reopened.audio, dry, dry, reverse, 0, 16, nullptr);
        Changes unbypass(bypass, 0, 3);
        REQUIRE(flush<S>(reopened, unbypass, !reverse, 4) == kResultOk);
        processBlock(*reopened.audio, dry, held, reverse, 0, 16, nullptr);
        reopened.stop();
        reopened.release();
    }
    std::printf("VST3 %s: partitions, precision, flush, timed bypass and recall passed\n",
                formatOf<S> == kSample32 ? "f32" : "f64");
}
} // namespace
