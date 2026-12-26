# Roadmap

Chassis currently provides standalone audio DSP, component execution, sequential rendering and CLAP export. [Media time](design/media-execution.md) and [standalone controls](design/component-schema.md#semantic-controls-versus-audio-topology) also work without audio processing. See the [workspace](../README.md#workspace) for available packages and the [validation record](design/validation.md) for what has been qualified.

## Active milestone — deployment readiness

The [first plug-in walkthrough](../examples/stereo-gain/README.md) completes the [authoring pass](design/effect-authoring.md): linked stereo traversal, main-only declarations and typed float controls now work in an external project. Both packaged effects matched their direct references at 48 kHz, but the compressor [failed one validator check](design/validation.md#first-stereo-plug-in-walkthrough). The [next task](next-runtime-slice.md) is to determine the supported sample-rate envelope and qualify activation at its boundaries before making wider deployment claims.

## Product readiness after authoring

- **Deployment:** qualify a current CLAP candidate and named-host save/reopen before making compatibility claims. Test a second adapter against the same processing and state expectations.
- **Editor integration:** prove attachment, resizing, focus, gestures, telemetry and teardown with a real host before committing to a toolkit. Keep the runtime window-independent.
- **Adoption:** have independent developers build and update a product using only public materials. Record blockers and review compatibility, distribution, licensing and support before proposing a release.

## Later decisions

- **Audio applications:** prioritize reproducible gaps in processing, routing and deployment. Keep independent source scheduling, mixing policy and project state with applications. Device streaming and third-party plug-in hosting are possible integrations, not current SDK services.
- **Visual processing:** use the timing experiment to decide what a visual caller needs beyond the existing APIs. No graphics backend or graph model has been selected.
- **Compatibility:** [stability criteria](design/sdk-baseline.md#core-stability-gates) are separate from the current development milestone.

### Plug-in deployment

VST3 is the next format to evaluate. The [wrapper review](research/vst3-wrapper-screen.md) and [native probes](design/validation.md#cross-format-differential-gate) are research, not a supported adapter. Qualify each format, editor integration and named host separately.
