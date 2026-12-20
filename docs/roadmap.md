# Roadmap

Chassis currently provides standalone audio DSP, component execution, sequential rendering and CLAP export. [Media time](design/media-execution.md) and [standalone controls](design/component-schema.md#semantic-controls-versus-audio-topology) also work without audio processing. See the [workspace](../README.md#workspace) for available packages and the [validation record](design/validation.md) for what has been qualified.

## Active milestone — measurement timing across variable audio blocks

The [concurrent display test](design/validation.md#headless-media-checks) delivered four recent peaks through existing telemetry without a new queue. It assumes one publication every 128 samples.

[Next experiment](next-runtime-slice.md): keep measurement time independent of callback boundaries. Compare different block partitions against a fixed-hop reference before deciding whether any reusable API is missing.

## Later decisions

- **Audio applications:** prioritize reproducible gaps in processing, routing and deployment. Keep independent source scheduling, mixing policy and project state with applications. Device streaming and third-party plug-in hosting are possible integrations, not current SDK services.
- **Visual processing:** use the timing experiment to decide what a visual caller needs beyond the existing APIs. No graphics backend or graph model has been selected.
- **Compatibility:** [stability criteria](design/sdk-baseline.md#core-stability-gates) are separate from the current development milestone.

### Plug-in deployment

VST3 is the next format to evaluate. The [wrapper review](research/vst3-wrapper-screen.md) and [native probes](design/validation.md#cross-format-differential-gate) are research, not a supported adapter. Qualify each format, editor integration and named host separately.
