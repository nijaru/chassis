# Roadmap

Chassis currently provides standalone audio DSP, component execution, sequential rendering and CLAP export. [Media time](design/media-execution.md) and [standalone controls](design/component-schema.md#semantic-controls-versus-audio-topology) also work without audio processing. See the [workspace](../README.md#workspace) for available packages and the [validation record](design/validation.md) for what has been qualified.

## Active milestone — concurrent measurement delivery

The [schedule simulation](design/validation.md#headless-media-checks) showed why the latest reading may be too new for a display. Four retained readings covered limited producer lead without changing audio during a display stall. This was a single-threaded test.

[Next experiment](next-runtime-slice.md): test publication across threads, including stalled readers and shutdown. Keep this separate from device synchronization and from any decision to provide a public queue.

## Later decisions

- **Audio applications:** prioritize reproducible gaps in processing, routing and deployment. Keep independent source scheduling, mixing policy and project state with applications. Device streaming and third-party plug-in hosting are possible integrations, not current SDK services.
- **Visual processing:** use the timing experiment to decide what a visual caller needs beyond the existing APIs. No graphics backend or graph model has been selected.
- **Compatibility:** [stability criteria](design/sdk-baseline.md#core-stability-gates) are separate from the current development milestone.

### Plug-in deployment

VST3 is the next format to evaluate. The [wrapper review](research/vst3-wrapper-screen.md) and [native probes](design/validation.md#cross-format-differential-gate) are research, not a supported adapter. Qualify each format, editor integration and named host separately.
