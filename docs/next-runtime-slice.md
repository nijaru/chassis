# Current task — prevent mismatched CLAP audio port declarations

[Milestone](roadmap.md#active-milestone--clap-audio-port-declarations) · [Authoring contract](design/authoring-api.md) · [Upgrade witness](design/validation.md#sdk-upgrade-rehearsal)

A main-only stereo effect must currently override `ClapExport::CLAP_AUDIO_PORTS`. Otherwise the default references an undeclared sidechain and the host sees initialization fail. An existing sidechain-capable consumer relies on that same default.

1. Trace the [export declaration](../crates/chassis-clap/src/lib.rs), [mapping validation](../crates/chassis-clap/src/audio.rs) and [main-only failure](../crates/chassis-clap/tests/host_main_only.rs). Identify what a developer can learn before loading a package and what information is lost during setup.
2. Compare explicit declarations, a safe default for known schemas and earlier actionable validation. Keep one source of truth for port validation. Preserve explicit mappings, stable host IDs and reciprocal in-place pairs. Do not infer host IDs from labels, dense positions or declaration order. Check compatibility with the unchanged M4 consumer before deciding on any source break.
3. Demonstrate the improvement for a main-only author. Check sidechain, instrument, event-only and invalid custom mappings. Keep format policy in the adapter; no runtime schema change merely to accommodate CLAP.
4. Run affected tests, workspace gates and the unchanged consumer upgrade check. Follow the packaged conformance workflow for adapter changes. Record what changed for authors and which mistakes still require setup validation. Reassess the next priority against concrete callers.
