// Standalone package host checks. Input, reference renders and block schedules
// come from the direct driver, never from calls into the module under test.
#pragma once
#include <chrono>
#include <functional>
#include <future>
#include <thread>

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
void processBlock(const Instance& instance, const Stereo<S>& dry, const Stereo<S>& expected,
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
    block.processMode = instance.mode;
    block.symbolicSampleSize = formatOf<S>;
    block.numSamples = count;
    block.numInputs = instance.inputCount;
    block.numOutputs = 1;
    block.inputs = inputs;
    block.outputs = &output;
    block.inputParameterChanges = changes;
    REQUIRE(instance.audio->process(block) == status);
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

void expectState(Instance& instance, const std::vector<std::uint8_t>& expected) {
    Stream saved;
    REQUIRE(instance.component->getState(&saved) == kResultOk);
    REQUIRE(saved.matches(expected.data(), expected.size()));
}

// Only the host waits. A timeout fails the test rather than hanging CI.
struct Signal {
    std::promise<void> event;
    std::future<void> ready = event.get_future();
    void send() { event.set_value(); }
    void wait() {
        REQUIRE(ready.wait_for(std::chrono::seconds(5)) == std::future_status::ready);
    }
};

struct QueuePause {
    Signal reading, resume;
    std::function<void()> reenter;
};

class PausedSave final : public Stream {
public:
    QueuePause pause;
    Signal processed;
private:
    bool first = true;
    tresult PLUGIN_API write(void* buffer, int32 size, int32* count) override {
        const auto status = Stream::write(buffer, size, count);
        if (first) {
            first = false;
            REQUIRE(*count > 0 && *count < size);
            pause.resume.send();
            processed.wait();
        }
        return status;
    }
};

class Pair final : public Loan<IParameterChanges> {
public:
    Pair(Queue& trim, Queue& bypass, bool reverse, QueuePause* pause = nullptr)
        : queues{&trim, &bypass}, pause(pause) {
        if (reverse) std::swap(queues[0], queues[1]);
    }
private:
    int32 PLUGIN_API getParameterCount() override { return 2; }
    IParamValueQueue* PLUGIN_API getParameterData(int32 index) override {
        if (pause && index == 1) {
            if (pause->reenter) pause->reenter();
            pause->reading.send();
            pause->resume.wait();
        }
        return index >= 0 && index < 2 ? queues[index] : nullptr;
    }
    IParamValueQueue* PLUGIN_API addParameterData(const ParamID&, int32&) override { return nullptr; }
    Queue* queues[2];
    QueuePause* pause;
};

template<typename S>
tresult flush(Instance& instance, IParameterChanges& changes, bool descriptors, int32 count = 0) {
    ProcessData block;
    block.processMode = instance.mode;
    block.symbolicSampleSize = formatOf<S>;
    block.numSamples = count;
    block.inputParameterChanges = &changes;
    AudioBusBuffers inputs[2]{}, output{};
    output.silenceFlags = 3;
    if (descriptors) {
        block.numInputs = instance.inputCount;
        block.numOutputs = 1;
        block.inputs = inputs;
        block.outputs = &output;
    }
    const auto result = instance.audio->process(block);
    REQUIRE(output.silenceFlags == 3);
    return result;
}

template<typename S>
void gainCases(IPluginFactory& factory, const PClassInfo& effect, IEditController& controller,
               ParamID level, int32 mode, const std::string& root) {
    std::ifstream file(root + (formatOf<S> == kSample32 ? "gain32.txt" : "gain64.txt"));
    Stereo<S> dry{}, wet{};
    for (auto* block : {&dry, &wet})
        for (auto& lane : *block)
            for (auto& sample : lane) REQUIRE(file >> sample);
    const auto expected = readFile(root + "gain.chss");
    const auto foreign = readFile(root + "initial.chss");
    Instance gain(factory, effect, formatOf<S>, mode, 1);
    gain.start();
    Changes start(level, 0.25, 0), ramp(level, 0.75, 7), step(level, 0.3, 0);
    Changes unknown(7003, 1, 0);
    REQUIRE(flush<S>(gain, start, true) == kResultOk);
    processBlock(gain, dry, wet, false, 0, 8, &unknown, kInvalidArgument);
    processBlock(gain, dry, wet, false, 0, 8, &ramp);
    processBlock(gain, dry, wet, true, 8, 8, &step);
    Stream invalid;
    REQUIRE(invalid.load(foreign.data(), foreign.size()));
    REQUIRE(gain.component->setState(&invalid) == kInvalidArgument);
    expectState(gain, expected);
    Stream preset;
    REQUIRE(preset.load(expected.data(), expected.size()));
    REQUIRE(flush<S>(gain, start, false) == kResultOk);
    REQUIRE(gain.component->setState(&preset) == kResultOk);
    expectState(gain, expected);
    processBlock(gain, dry, wet, true, 8, 8, nullptr);
    gain.stop();
    Stream saved;
    REQUIRE(gain.component->getState(&saved) == kResultOk && saved.matches(expected.data(), expected.size()));
    gain.release();
    Instance fresh(factory, effect, formatOf<S>, mode, 1);
    saved.rewind();
    REQUIRE(fresh.component->setState(&saved) == kResultOk);
    saved.rewind();
    REQUIRE(controller.setComponentState(&saved) == kResultOk);
    REQUIRE(controller.getParamNormalized(level) == 0.3);
    fresh.start();
    processBlock(fresh, dry, wet, false, 8, 8, nullptr);
    fresh.stop();
    fresh.release();
}

template<typename S>
void precisionCases(IPluginFactory& factory, const PClassInfo& effect, ParamID trim,
                    const std::string& root, const std::vector<std::uint8_t>& initial,
                    IEditController& controller, ParamID bypass, int32 mode) {
    const auto bypassed = readFile(root + "bypassed.chss");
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
            Instance instance(factory, effect, formatOf<S>, mode);
            restore(instance, initial);
            instance.start();
            // Supply valid slots of the wrong negotiated type, not a mistagged union.
            using Other = std::conditional_t<std::is_same_v<S, float>, double, float>;
            Stereo<Other> wrong{};
            wrong[0].fill(1);
            wrong[1].fill(-1);
            Changes rejected(trim, 1.0, 0);
            const int32 other = mode == kOffline ? kRealtime : kOffline;
            ProcessSetup activeSetup{other, formatOf<S>, 512, 48000.0};
            REQUIRE(instance.audio->setupProcessing(activeSetup) != kResultOk);
            for (int32 invalid : {other, int32{-1}}) {
                instance.mode = invalid;
                processBlock(instance, dry, rounded, inPlace, 0, 4, &rejected, kInvalidArgument);
                REQUIRE(flush<S>(instance, rejected, inPlace) == kInvalidArgument);
                expectState(instance, initial);
            }
            instance.mode = mode;
            processBlock(instance, wrong, wrong, inPlace, 0, 4, &rejected, kInvalidArgument);
            processBlock(instance, dry, rounded, inPlace, 0, 16, nullptr);
            // Load twice while an older block owns DSP. Its output is valid,
            // but its endpoint must not replace the newer clean-mode preset.
            QueuePause pause;
            // Exercise the same rejected operations from inside the foreign
            // queue callback and from another thread while it is suspended.
            pause.reenter = [&] {
                processBlock(instance, dry, held, !inPlace, 0, 4, nullptr, kResultFalse);
                REQUIRE(instance.audio->setProcessing(false) == kResultFalse);
                REQUIRE(instance.component->setActive(false) == kResultFalse);
            };
            Queue high(trim, 0.75, 0), off(bypass, 0, 0);
            Pair old(high, off, inPlace, &pause);
            std::thread worker([&] {
                processBlock(instance, dry, held, inPlace, 0, 4, &old);
            });
            pause.reading.wait();
            pause.reenter();
            restore(instance, bypassed);
            expectState(instance, bypassed);
            restore(instance, before);
            Stream truncated;
            REQUIRE(truncated.load(initial.data(), initial.size() - 1));
            REQUIRE(instance.component->setState(&truncated) != kResultOk);
            expectState(instance, before);
            pause.resume.send();
            worker.join();
            expectState(instance, before);
            // The next implicit ramp must use the replacement's anchor, even
            // when a rejected audio request consumes the load first.
            if (inPlace) {
                processBlock(instance, wrong, wrong, inPlace, 0, 4, &rejected, kInvalidArgument);
                expectState(instance, before);
            }
            int32 start = 0;
            for (const auto& segment : segments) {
                // Realtime and prefetch can alternate without setup, even mid-ramp.
                if (mode != kOffline) {
                    instance.mode = instance.mode == kRealtime ? kPrefetch : kRealtime;
                }
                Changes changes(trim, segment.endpoint, segment.offset);
                processBlock(instance, dry, ramped, inPlace, start, segment.count,
                             segment.offset < 0 ? nullptr : &changes);
                start += segment.count;
            }
            REQUIRE(start == 16);
            instance.stop();
            instance.configure(other);
            instance.start();
            processBlock(instance, dry, held, inPlace, 0, 16, nullptr);
            instance.stop();
            Stream saved;
            REQUIRE(instance.component->getState(&saved) == kResultOk);
            REQUIRE(saved.matches(after.data(), after.size()));
            instance.release();
            Instance fresh(factory, effect, formatOf<S>, mode);
            saved.rewind();
            REQUIRE(fresh.component->setState(&saved) == kResultOk);
            fresh.start();
            processBlock(fresh, dry, held, inPlace, 0, 16, nullptr);
            // Stop without any further audio or flush. Handback must carry
            // pending bypass and mode as well as trim into the next activation.
            restore(fresh, bypassed);
            fresh.stop();
            expectState(fresh, bypassed);
            fresh.start();
            processBlock(fresh, dry, dry, inPlace, 0, 16, nullptr);
            fresh.stop();
            fresh.release();
        }
    }
    const auto midpoint = readFile(root + "expected.chss"); // Plain trim 0.25, bypass off.
    const auto flushed = readFile(root + "flushed.chss");
    for (bool reverse : {false, true}) {
        Instance instance(factory, effect, formatOf<S>, mode);
        restore(instance, initial);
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
        processBlock(instance, dry, dry, reverse, 0, 4, &invalid, kInvalidArgument);
        Stream current;
        REQUIRE(instance.component->getState(&current) == kResultOk);
        REQUIRE(current.matches(flushed.data(), flushed.size()));

        // Unbypass at the first ramp endpoint, then bypass mid-ramp. Trim
        // must reach 0.75 even though the last eleven frames sound dry.
        Queue mid(trim, 0.5, 3), off(bypass, 0, 3), end(trim, 0.75, 3), again(bypass, 1, 1);
        PausedSave previous;
        Pair first(mid, off, reverse, &previous.pause), second(end, again, reverse);
        std::thread worker([&] {
            processBlock(instance, dry, mixed, reverse, 0, 4, &first);
            previous.processed.send();
        });
        // Capture while process owns the runtime. Then suspend a second save
        // after a short write until audio has changed both controls.
        previous.pause.reading.wait();
        ReentrantStream nested(instance.component);
        REQUIRE(instance.component->getState(&nested) == kResultOk && nested.checked);
        Stream during;
        REQUIRE(instance.component->getState(&during) == kResultOk);
        REQUIRE(during.matches(flushed.data(), flushed.size()));
        REQUIRE(instance.component->getState(&previous) == kResultOk);
        worker.join();
        REQUIRE(previous.matches(flushed.data(), flushed.size()));
        Stream next;
        REQUIRE(instance.component->getState(&next) == kResultOk);
        REQUIRE(next.matches(midpoint.data(), midpoint.size()));
        processBlock(instance, dry, mixed, reverse, 4, 4, &second);
        processBlock(instance, dry, mixed, reverse, 8, 8, nullptr);
        Stream latest;
        REQUIRE(instance.component->getState(&latest) == kResultOk);
        REQUIRE(latest.matches(bypassed.data(), bypassed.size()));
        Instance snapshot(factory, effect, formatOf<S>, mode);
        previous.rewind();
        REQUIRE(snapshot.component->setState(&previous) == kResultOk);
        snapshot.start();
        processBlock(snapshot, dry, dry, reverse, 0, 16, nullptr);
        snapshot.stop();
        snapshot.release();
        instance.stop();
        Stream saved;
        REQUIRE(instance.component->getState(&saved) == kResultOk);
        REQUIRE(saved.matches(bypassed.data(), bypassed.size()));
        instance.release();

        Instance reopened(factory, effect, formatOf<S>, mode);
        saved.rewind();
        REQUIRE(reopened.component->setState(&saved) == kResultOk);
        saved.rewind();
        REQUIRE(controller.setComponentState(&saved) == kResultOk);
        REQUIRE(controller.getParamNormalized(bypass) == 1 && controller.getParamNormalized(trim) == 0.75);
        REQUIRE(controller.setParamNormalized(bypass, 0) == kResultOk);
        reopened.start();
        processBlock(reopened, dry, dry, reverse, 0, 16, nullptr);
        Changes unbypass(bypass, 0, 3);
        REQUIRE(flush<S>(reopened, unbypass, !reverse, 4) == kResultOk);
        processBlock(reopened, dry, held, reverse, 0, 16, nullptr);
        // Flush follows the pending load. Only its addressed control wins.
        restore(reopened, initial);
        Changes enable(bypass, 1, 0);
        REQUIRE(flush<S>(reopened, enable, reverse) == kResultOk);
        processBlock(reopened, dry, dry, reverse, 0, 16, nullptr);
        REQUIRE(flush<S>(reopened, unbypass, !reverse, 4) == kResultOk);
        expectState(reopened, initial);
        processBlock(reopened, dry, rounded, reverse, 0, 16, nullptr);
        reopened.stop();
        reopened.release();
    }
    std::printf("VST3 %s %s: partitions, precision, flush, timed bypass, overlap rejection, concurrent save, active load and recall passed\n",
                mode == kOffline ? "offline" : (mode == kRealtime ? "realtime" : "prefetch"),
                formatOf<S> == kSample32 ? "f32" : "f64");
}
} // namespace
