# Current task — automation across render and streaming blocks

Exercise the [active milestone](roadmap.md#active-milestone--automation-across-render-and-streaming-blocks) with a stateful insert under two scheduling models. A sequential renderer and a caller receiving irregular blocks must reproduce the same continuous automation without allocating on the processing path.

Read [architecture](architecture.md#realtime-and-failure-boundaries), [runtime](design/runtime.md), [parameters and state](design/parameters-state.md), [block delivery](design/composition.md#block-delivery) and the [embedded compressor](design/authoring-api.md#embedded-compressor). Compare `RenderBlock::ramp`, `examples/clap-conformance/dsp/examples/offline_edit.rs` and `tools/device-probe/src/lib.rs`. Check whether the existing API already serves both callers before changing it.

- Verify a multi-block wet/dry ramp against an independent sample reference under `RenderPlan` and caller-scheduled blocks. Include one-frame blocks, an interior start and end, a transient while dry, short final blocks, and an omitted-anchor negative control. Compare completed parameter values as well as output.
- If callers duplicate clipping logic, extract only the shared block-local projection. Keep curve choice, timeline ownership and scheduling outside it. Preserve plain and normalized semantics, integer bounds and allocation behavior. Trace existing public callers before changing a contract and migrate affected uses.
- Run processing heap checks and applicable workspace and probe tests. Do not run live devices or claim new format qualification from Rust tests. Do not add a general sequencer or an automation document model.

Record the decision and evidence, then advance the roadmap and this file.
