# Current task — conventional topology and controls

[Milestone](roadmap.md) · [Caller sketches](design/effect-authoring.md) · [Schema contract](design/component-schema.md)

Compare the [main-only gain](../crates/chassis-clap/tests/host_main_only.rs) and [linked compressor](../crates/chassis-runtime/examples/embedded_compressor.rs). Start with the smallest ordinary Rust declaration that removes repeated main-port descriptors, layout policy and CLAP mapping work. Preserve existing sidechain-capable exports, explicit deployment IDs, dynamic schemas and direct-only builds.

Then evaluate a typed control declaration reused for schema construction, activation and event addressing. Check type/key diagnostics, reordered declarations, label changes, independent instances, invalid mappings and recall. Keep dense handles local to the bound schema. Compare explicit and proposed code before promoting helpers; do not introduce a second lifecycle or mandatory derive.

Record what callers still repeat, run affected release and workspace checks, and update the authoring guide and task.
