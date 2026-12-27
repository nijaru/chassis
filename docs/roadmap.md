# Roadmap

Chassis should be useful for signal processing without a plug-in, component or engine. See the [architecture](architecture.md) for boundaries, the [workspace](../README.md#workspace) for available packages and [validation](design/validation.md) for measured results.

## Active milestone — standalone DSP interfaces

The [EQ](design/validation.md#standalone-eq-baseline), [linked compressor](design/validation.md#standalone-linked-compressor-baseline) and [streaming analyzer](design/validation.md#standalone-spectral-baseline) now have reproducible standalone correctness, resource and timing checks on macOS arm64. EQ showed no consistent late-decay penalty. Compressor history matters even during silence. FFT work depends on completed windows, so keep streaming analysis independent of in-place transforms.

The [planar stereo trial](design/validation.md#planar-stereo-chain) retained ordinary slices. The [dual-precision insert](design/validation.md#dual-precision-embedded-compressor) handles f32 and f64 through one detector and rounds only the completed mix. Neither required a new buffer abstraction. The [next task](next-runtime-slice.md) is to let a standalone caller change compression settings during release without rebuilding the detector. Require explicit history behavior, validated changes and bounded application.

## Decisions after measurement

1. **DSP interfaces.** Use the [standalone qualification policy](design/validation.md#standalone-dsp-qualification) for subsequent precision, setup reuse or settings changes. Specify history behavior and migrate affected callers. Avoid a universal processing trait.
2. **Execution.** Prototype a path combining standalone DSP with a managed component. Compare it to direct processing and the [stereo composition contracts](design/composition.md). Require equivalent timing, routing, failure and reclamation behavior before replacing specialized paths. A general graph or scheduler is not a prerequisite.
3. **Component and deployment integration.** Recheck direct embedding, authoring cost, state interchange and both format consumers after foundation changes. Review adoption, compatibility, distribution and licensing before proposing a release.

## Shared core stability

Test default time, DSP and runtime independently of optional features. Keep the [unchanged consumer and saved-state check](design/validation.md#sdk-upgrade-rehearsal) as a regression witness. Review intentional breaks explicitly against the [core stability gates](design/sdk-baseline.md#core-stability-gates); do not move the baseline to hide a regression. Reproduce shared defects without a host.

## Plug-in deployment

Maintain CLAP and the [two isolated native VST3 exports](design/validation.md#two-vst3-exports) as regression consumers while adapter expansion is paused. Resume VST3 work with [declaration admission](research/vst3-deployment.md) before broadening export support. Qualify format conformance, editor integration and named hosts separately. The [REAPER smoke](design/validation.md#reaper-786-candidate-refresh) applies only to its CLAP candidate.

## Later decisions

Device streaming, third-party hosting and editor toolkits need concrete consumers. Keep application documents, scheduling policy and mixing decisions with applications. Use [independent media schedules](design/media-execution.md#independent-schedules) to test shared timing requirements before introducing graphics or a common media executor.
