#pragma once
#include "pluginterfaces/base/ibstream.h"
#include "pluginterfaces/vst/ivstaudioprocessor.h"
#include "pluginterfaces/vst/ivsteditcontroller.h"
#include "pluginterfaces/vst/ivstparameterchanges.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstring>

namespace {
using namespace Steinberg;
using namespace Steinberg::Vst;

// These objects are lent on the host stack; the fixture never queries or owns them.
template <class Interface>
class Loan : public Interface {
    tresult PLUGIN_API queryInterface(const TUID, void** out) override {
        if (out) *out = nullptr;
        return kNoInterface;
    }
    uint32 PLUGIN_API addRef() override { return 1; }
    uint32 PLUGIN_API release() override { return 1; }
};

class Stream final : public Loan<IBStream> {
public:
    bool load(const std::uint8_t* bytes, std::size_t size) {
        if (size > data.size()) return false;
        std::memcpy(data.data(), bytes, size);
        length = size;
        position = 0;
        return true;
    }

    bool matches(const std::uint8_t* bytes, std::size_t size) const {
        return size == length && std::memcmp(data.data(), bytes, size) == 0;
    }

    void rewind() { position = 0; }

private:
    tresult PLUGIN_API read(void* buffer, int32 size, int32* count) override {
        if (!buffer || size < 0) return kInvalidArgument;
        const auto n = std::min({static_cast<std::size_t>(size), length - position, chunk});
        std::memcpy(buffer, data.data() + position, n);
        position += n;
        if (count) *count = static_cast<int32>(n);
        return kResultOk;
    }

    tresult PLUGIN_API write(void* buffer, int32 size, int32* count) override {
        if (!buffer || size < 0) return kInvalidArgument;
        const auto n = std::min({static_cast<std::size_t>(size), data.size() - position, chunk});
        if (size != 0 && n == 0) return kOutOfMemory;
        std::memcpy(data.data() + position, buffer, n);
        position += n;
        length = std::max(length, position);
        if (count) *count = static_cast<int32>(n);
        return kResultOk;
    }

    tresult PLUGIN_API seek(int64, int32, int64*) override { return kNotImplemented; }
    tresult PLUGIN_API tell(int64*) override { return kNotImplemented; }

    static constexpr std::size_t chunk = 9;
    std::array<std::uint8_t, 4096> data{};
    std::size_t length = 0;
    std::size_t position = 0;
};

constexpr int32 frames = 4;
using Block = std::array<double, frames>;

class Queue final : public Loan<IParamValueQueue> {
public:
    Queue(ParamID id, double endpoint, int32 at) : id(id), endpoint(endpoint), at(at) {}

private:
    ParamID PLUGIN_API getParameterId() override { return id; }
    int32 PLUGIN_API getPointCount() override { return 1; }
    tresult PLUGIN_API getPoint(int32 index, int32& offset, ParamValue& value) override {
        if (index != 0) return kInvalidArgument;
        offset = at; // The preceding anchor is implicit at sample -1.
        value = endpoint;
        return kResultOk;
    }
    tresult PLUGIN_API addPoint(int32, ParamValue, int32&) override { return kNotImplemented; }

    ParamID id;
    double endpoint;
    int32 at;
};

class Changes final : public Loan<IParameterChanges> {
public:
    Changes(ParamID id, double endpoint, int32 at = frames - 1) : queue(id, endpoint, at) {}

private:
    int32 PLUGIN_API getParameterCount() override { return 1; }
    IParamValueQueue* PLUGIN_API getParameterData(int32 index) override {
        return index == 0 ? &queue : nullptr;
    }
    IParamValueQueue* PLUGIN_API addParameterData(const ParamID&, int32&) override {
        return nullptr;
    }

    Queue queue;
};

template<int32 inputCount>
bool render(IAudioProcessor& audio, IParameterChanges* changes, const Block& expected,
            double tolerance, tresult status = kResultOk) {
    Block left{1.0, 1.0, 1.0, 1.0};
    Block right{-1.0, -1.0, -1.0, -1.0};
    double* slots[]{left.data(), right.data()};
    static_assert(inputCount == 1 || inputCount == 2);
    double* inactive[]{nullptr, nullptr};
    AudioBusBuffers inputs[inputCount]{}, output{};
    inputs[0].numChannels = output.numChannels = 2;
    inputs[0].channelBuffers64 = output.channelBuffers64 = slots;
    if constexpr (inputCount == 2) {
        inputs[1].numChannels = 2;
        inputs[1].channelBuffers64 = inactive;
    }
    ProcessData block;
    block.processMode = kOffline;
    block.symbolicSampleSize = kSample64;
    block.numSamples = frames;
    block.numInputs = inputCount;
    block.numOutputs = 1;
    block.inputs = inputs;
    block.outputs = &output;
    block.inputParameterChanges = changes;
    output.silenceFlags = 3;
    if (audio.process(block) != status) return false;
    if (output.silenceFlags != (status == kResultOk ? 0u : 3u)) return false;
    for (std::size_t i = 0; i < expected.size(); ++i) {
        if (!(std::abs(left[i] - expected[i]) <= tolerance &&
              std::abs(right[i] + expected[i]) <= tolerance)) return false;
    }
    return true;
}

Block ramp(double from, double to) {
    Block values{};
    for (std::size_t i = 0; i < values.size(); ++i) {
        const double coordinate = from + (to - from) * (i + 1) / frames;
        values[i] = coordinate * coordinate;
    }
    return values;
}
} // namespace
