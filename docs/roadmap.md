# Roadmap

Chassis currently provides standalone audio DSP, component execution, sequential rendering and CLAP export. [Media time](design/media-execution.md) and [standalone controls](design/component-schema.md#semantic-controls-versus-audio-topology) also work without audio processing. See the [workspace](../README.md#workspace) for available packages and the [validation record](design/validation.md) for what has been qualified.

## Shared core stability

Every deployment depends on the [core stability gates](design/sdk-baseline.md#core-stability-gates). Test the default time, DSP and runtime crates independently of optional features. Keep the [unchanged consumer and saved-state check](design/validation.md#sdk-upgrade-rehearsal) running as the SDK evolves. Reproduce shared failures without a host and fix them before adding adapter workarounds.

## Active milestone — second plug-in format

The [first plug-in walkthrough](../examples/stereo-gain/README.md) completes the [authoring pass](design/effect-authoring.md): linked stereo traversal, main-only declarations and typed float controls now work in an external project. Both packaged effects matched their direct references at 48 kHz. The [compressor rate issue](design/validation.md#compressor-rate-qualification) is resolved, and the [macOS headless checks](design/validation.md#headless-clap-candidate-at-4aed1a7) passed. The [REAPER 7.86 check](design/validation.md#reaper-786-candidate-refresh) passed for the same-build CLAP fixtures. An independent host [loaded the first offline VST3 package](design/validation.md#vst3-offline-module). [Both precisions](design/validation.md#dual-precision-vst3-package) now match the direct reference across block partitions. The [next task](next-runtime-slice.md) is handling host edits with and without audio before addressing realtime ownership.

## Product readiness after authoring

- **Deployment:** test a second adapter against the same processing and state expectations. Refresh named-host checks when the corresponding support claim changes.
- **Editor integration:** prove attachment, resizing, focus, gestures, telemetry and teardown with a real host before committing to a toolkit. Keep the runtime window-independent.
- **Adoption:** have independent developers build and update a product using only public materials. Record blockers and review compatibility, distribution, licensing and support before proposing a release.

## Later decisions

- **Audio applications:** prioritize reproducible gaps in processing, routing and deployment. Keep independent source scheduling, mixing policy and project state with applications. Device streaming and third-party plug-in hosting are possible integrations, not current SDK services.
- **Visual processing:** use the timing experiment to decide what a visual caller needs beyond the existing APIs. No graphics backend or graph model has been selected.
- **Compatibility:** [stability criteria](design/sdk-baseline.md#core-stability-gates) are separate from the current development milestone.

### Plug-in deployment

The [native package plan](research/vst3-deployment.md) keeps the experimental export outside the public SDK while processing and host contracts are qualified. The [wrapper review](research/vst3-wrapper-screen.md) and [native probes](design/validation.md#cross-format-differential-gate) are research, not a supported adapter. Qualify each format, editor integration and named host separately.
