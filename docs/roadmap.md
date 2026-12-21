# Roadmap

Chassis currently provides standalone audio DSP, component execution, sequential rendering and CLAP export. [Media time](design/media-execution.md) and [standalone controls](design/component-schema.md#semantic-controls-versus-audio-topology) also work without audio processing. See the [workspace](../README.md#workspace) for available packages and the [validation record](design/validation.md) for what has been qualified.

## Active milestone — interrupted range renders

The [runnable range example](design/validation.md#stateful-playback-after-a-seek) now reproduces a continuous selection by replaying the source. The [next task](next-runtime-slice.md) is to check what a caller can keep after cancellation and how to resume without duplicating output or losing detector history.

## Developer workflow check

After the interrupted render, test the SDK from a fresh consumer checkout. Use only the public authoring docs to embed a small effect, automate a parameter, restore state and package the same component as CLAP. Compare direct and exported output on the same input. Record undocumented steps, platform assumptions and validation failures before choosing the next API change. A successful build alone does not qualify a format or a host.

## Later decisions

- **Audio applications:** prioritize reproducible gaps in processing, routing and deployment. Keep independent source scheduling, mixing policy and project state with applications. Device streaming and third-party plug-in hosting are possible integrations, not current SDK services.
- **Visual processing:** use the timing experiment to decide what a visual caller needs beyond the existing APIs. No graphics backend or graph model has been selected.
- **Compatibility:** [stability criteria](design/sdk-baseline.md#core-stability-gates) are separate from the current development milestone.

### Plug-in deployment

VST3 is the next format to evaluate. The [wrapper review](research/vst3-wrapper-screen.md) and [native probes](design/validation.md#cross-format-differential-gate) are research, not a supported adapter. Qualify each format, editor integration and named host separately.
