# Current task — first stereo plug-in

[Milestone](roadmap.md) · [Authoring guide](design/authoring-api.md) · [External trial](design/validation.md#external-effect-authoring-trial)

Give a developer one route from the single-file [gain](../crates/chassis-runtime/examples/embedded_gain.rs) to a packaged, main-only stereo effect. Reuse the verified topology, control and dual-precision patterns. Keep direct builds independent of CLAP and deployment metadata out of DSP. Do not require readers to extract code from a host test.

Follow the instructions from a fresh external Cargo project at a pinned revision. Check direct automation and recall, exported port enumeration and both precisions. Repeat the authoring steps with the stateful compressor to expose gain-specific assumptions. Package and run the workflow's pinned validator. Distinguish in-process evidence, package validation and real-host qualification. Record remaining manual steps and advance the roadmap.
