# Current task — choose a deployable VST3 path

[Milestone](roadmap.md) · [Wrapper review](research/vst3-wrapper-screen.md) · [Native probes](design/validation.md#cross-format-differential-gate)

The [macOS CLAP candidate](design/validation.md#headless-clap-candidate-at-4aed1a7) passed the [same-build REAPER smoke](design/validation.md#reaper-786-candidate-refresh). Keep that evidence scoped to the tested fixtures. Do not repeat the live run for routine core work.

Assess what separates the native VST3 probes from a loadable stereo effect using the same component as CLAP. Check distribution rights, dependency ownership, ABI safety, controller synchronization, automation timing and state restoration before selecting a route. The screened wrapper lost automation timing; do not assume conversion is transparent.

Define a bounded first package and an independent host or validator check. Prefer a working end-to-end export over another isolated queue experiment. Keep host types out of the runtime and do not claim VST3 support from research probes.
