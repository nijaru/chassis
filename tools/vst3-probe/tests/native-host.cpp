#include "host-fixtures.hpp"

// Return the source line of any failed check, for the Rust test to report.
#define CHECK(expr) do { if (!(expr)) return __LINE__; } while (false)

extern "C" std::int32_t chassis_probe_restore(
    IComponent* component, IEditController* controller, const void* fixture,
    tresult (*set_active)(const void*, bool), const std::uint8_t* preset, std::size_t size,
    ParamID trim) {
    constexpr double plain = 0.3;
    constexpr double endpoint = 0.875;
    constexpr double continuation = 0.5;
    constexpr double tolerance = 4e-16;

    Stream stream;
    CHECK(stream.load(preset, size));
    CHECK(component->setState(&stream) == kResultOk);
    stream.rewind(); // The same component state goes to the separate edit controller.
    CHECK(controller->setComponentState(&stream) == kResultOk);
    const auto position = controller->getParamNormalized(trim);
    CHECK(position == std::sqrt(plain));
    CHECK(position * position != plain); // A scalar normalized edit would change saved bits.
    // A failed controller restore must not replace its presentation.
    Stream bad;
    CHECK(bad.load(preset, size - 1));
    CHECK(controller->setComponentState(&bad) == kInvalidArgument);
    CHECK(controller->getParamNormalized(trim) == position);

    void* raw_audio = nullptr;
    CHECK(component->queryInterface(INLINE_UID_OF(IAudioProcessor), &raw_audio) == kResultOk);
    CHECK(raw_audio != nullptr);
    struct Owner {
        IAudioProcessor* audio;
        ~Owner() { audio->release(); }
    } owner{static_cast<IAudioProcessor*>(raw_audio)};
    auto& audio = *owner.audio;
    ProcessSetup setup{kOffline, kSample64, frames, 48000.0};
    CHECK(audio.setupProcessing(setup) == kResultOk);
    CHECK(set_active(fixture, true) == kResultOk);
    CHECK(audio.setProcessing(true) == kResultOk);
    CHECK(render<1>(audio, nullptr, {plain, plain, plain, plain}, 0));
    Stream saved;
    CHECK(component->getState(&saved) == kResultOk);
    CHECK(saved.matches(preset, size));

    Changes first(trim, endpoint);
    CHECK(render<1>(audio, &first, ramp(position, endpoint), tolerance));
    Changes second(trim, continuation);
    CHECK(render<1>(audio, &second, ramp(endpoint, continuation), tolerance));
    CHECK(audio.setProcessing(false) == kResultOk);
    CHECK(set_active(fixture, false) == kResultOk);
    return 0;
}
