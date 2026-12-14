# Current execution plan

**Target: M4, the component core.** Before accepting the [candidate SDK baseline](design/sdk-baseline.md), check that applications can build above the runtime without hitting core-surface blockers. The [architecture](architecture.md) sets ownership; the [roadmap](roadmap.md#core-stability-gates) sets the exit criteria. This plan does not approve compatibility, a release or new packages.

The [candidate checks at `bda43eb`](design/validation.md#m4-candidate--bda43eb) cover the runtime and CLAP export. The [REAPER smoke](design/validation.md#reaper-786-candidate-refresh) is separate integration evidence. Routine qualification is headless. Keep the [audited Clack pin](research/clack-pinned-adapter-audit.md).

## Consumer review

The [offline edit and stateful chain](design/validation.md#offline-edit-and-stateful-chain-at-7ec480b) found no core blocker for these workloads. Keep the renderer and closed set of stage types in the caller. Preparing a fresh instance preserves the old plan on failure; on success the caller owns control handoff, history reset and compensation. Do not transfer gesture tokens between instances.

- **Control meaning:** a generic client can inspect the domain and use the descriptor’s text policy. Both [trim](../examples/clap-conformance/dsp/src/lib.rs) and [long delay](../examples/clap-delayed-probe/src/lib.rs) span 0–1, but only a component-aware client knows one scales amplitude and the other selects a delay at a threshold. Neither range nor formatted text establishes DSP intent. No reviewed caller needs generic semantic discovery.
- **Time:** translating source frames to block offsets and shifting output by the accepted latency sufficed. Keep the regression checks at block boundaries. Neither project timelines nor shared time types are needed for these cases.

## Qualify and review the declared core

No runtime blocker surfaced in the consumer review. Keep exact pins and use the reviewed core for pre-alpha application work. Before promising compatibility, review the [candidate boundary](design/sdk-baseline.md), close any outstanding target checks and retain the tested sources, lockfile and state fixtures. Investigate the validator’s denormal timing warnings with matched inputs before attributing them to the runtime.

Use the existing [cross-format evidence](design/validation.md#cross-format-differential-gate) to challenge changed contracts. The wrapper screen, native VST3 processing and recall probes, and macOS output probe do not establish production support. Repeat affected comparisons against the same preset, signal and source trajectory. Require exact results for identical arithmetic and justified tolerances for conversion. Keep host automation on recall, device recovery and backend selection separate.

Decide [Rust source, CHSS and host sessions](design/sdk-baseline.md#three-independent-compatibility-decisions) independently. Keep exact pins until approval. Retain unchanged consumer sources and dependency resolution, independent historical bytes and the writer's project and media for any cross-build host claim. Same-build reopen is not an upgrade test.

After closing M4 core blockers, let real consumer pressure (not only synthetic in-repo probes) drive the first Phase 2 foundation and composition work. No production higher layer is required for M4.
