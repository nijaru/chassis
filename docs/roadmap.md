# Roadmap

Chassis currently provides standalone audio DSP, component execution, sequential rendering and CLAP export. [Media time](design/media-execution.md) and [standalone controls](design/component-schema.md#semantic-controls-versus-audio-topology) also work without audio processing. See the [workspace](../README.md#workspace) for available packages and the [validation record](design/validation.md) for what has been qualified.

## Active milestone — effect authoring

Make a conventional effect simple to write without reducing what an advanced component can express. The [redesign](design/effect-authoring.md) defines five caller cases. The [current task](next-runtime-slice.md) checks the external authoring workflow. No API freeze is implied.

1. **Linked DSP — complete.** The [stereo transform](design/validation.md#linked-stereo-transform) removes endpoint reconstruction from the compressor while retaining explicit views for custom routing.
2. **Topology and float controls — complete.** Main-only schemas and their CLAP mapping no longer require manual port tables. [Static float declarations](design/authoring-api.md#parameters-and-state) reuse the same key and type for setup, automation and export. Dynamic metadata and custom layouts retain explicit paths.
3. **Prove the developer workflow.** Provide one route from direct gain to a packaged plug-in. Repeat it outside the workspace without reading host tests. Include a stateful effect, both sample precisions, invalid setup diagnostics and state recall. Preserve standalone analysis and direct-only builds.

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
