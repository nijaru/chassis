# Roadmap

Chassis currently provides standalone audio DSP, component execution, sequential rendering and CLAP export. [Media time](design/media-execution.md) and [standalone controls](design/component-schema.md#semantic-controls-versus-audio-topology) also work without audio processing. See the [workspace](../README.md#workspace) for available packages and the [validation record](design/validation.md) for what has been qualified.

## Active milestone — first stereo plug-in

The [main-only stereo tests](design/validation.md#main-only-stereo-effect) demonstrate dual-precision processing without a sidechain. The [next task](next-runtime-slice.md) is to give a new author a single route from the direct gain example to a packaged effect, without asking them to extract code from a host test or the conformance suite.

## Later decisions

- **Audio applications:** prioritize reproducible gaps in processing, routing and deployment. Keep independent source scheduling, mixing policy and project state with applications. Device streaming and third-party plug-in hosting are possible integrations, not current SDK services.
- **Visual processing:** use the timing experiment to decide what a visual caller needs beyond the existing APIs. No graphics backend or graph model has been selected.
- **Compatibility:** [stability criteria](design/sdk-baseline.md#core-stability-gates) are separate from the current development milestone.

### Plug-in deployment

VST3 is the next format to evaluate. The [wrapper review](research/vst3-wrapper-screen.md) and [native probes](design/validation.md#cross-format-differential-gate) are research, not a supported adapter. Qualify each format, editor integration and named host separately.
