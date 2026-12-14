# Current execution plan

**Target: M4, the component core.** Before accepting the [candidate SDK baseline](design/sdk-baseline.md), check that applications can build above the runtime without hitting core-surface blockers. The [architecture](architecture.md) sets ownership; the [roadmap](roadmap.md#core-stability-gates) sets the exit criteria. This plan does not approve compatibility, a release or new packages.

Keep the demonstrated [fixed-resource](design/validation.md#fixed-resource-execution-costs-and-m1-exit--2026-11-12), [control](design/validation.md#bounded-clap-product-controls-and-m2-exit--2026-11-13) and [resource](design/validation.md#prepared-resource-shutdown-and-m3-exit--2026-11-30) behavior. The [headless checks](design/validation.md#headless-candidate--ddda1d7) and [REAPER 7.86 smoke](design/validation.md#reaper-786-candidate-refresh) passed at `ddda1d7`, followed by the [candidate compatibility checks](design/validation.md#candidate-compatibility-review) (independent CHSS v1 wire bytes, pinned trim state/CLAP identities and external lockfile replay). These results apply to their recorded revisions. Keep the [audited Clack pin](research/clack-pinned-adapter-audit.md).

## Consumer review

The [offline edit and stateful chain](design/validation.md#offline-edit-and-stateful-chain-at-7ec480b) found no core blocker for these workloads. Keep the renderer and closed set of stage types in the caller. Preparing a fresh instance preserves the old plan on failure; on success the caller owns control handoff, history reset and compensation. Do not transfer gesture tokens between instances.

- **Control meaning:** a generic client can inspect the domain and use the descriptor’s text policy. Both [trim](../examples/clap-conformance/dsp/src/lib.rs) and [long delay](../examples/clap-delayed-probe/src/lib.rs) span 0–1, but only a component-aware client knows one scales amplitude and the other selects a delay at a threshold. Neither range nor formatted text establishes DSP intent. No reviewed caller needs generic semantic discovery.
- **Time:** translating source frames to block offsets and shifting output by the accepted latency sufficed. Keep the regression checks at block boundaries. Neither project timelines nor shared time types are needed for these cases.

## Qualify and review the declared core

Consolidate the consumer results with the [candidate review](design/validation.md#candidate-compatibility-review). Preserve the [matched cost checks](design/validation.md#constant-span-cursor-evaluation--2026-11-30), including changing controls, topology, alias and trajectory cases. Refresh the [headless gates](design/validation.md#automated-headless-gates), relevant concurrency, unload and unsafe checks, packaged CLAP validator/fuzz and supported [host scenarios](design/validation.md#reaper-786-candidate-refresh) on the chosen candidate. Record revision, platform, toolchain, exclusions and failures in validation.

Use the existing [cross-format evidence](design/validation.md#cross-format-differential-gate) to challenge changed contracts. The wrapper screen, native VST3 processing and recall probes, and macOS output probe do not establish production support. Repeat affected comparisons against the same preset, signal and source trajectory. Require exact results for identical arithmetic and justified tolerances for conversion. Keep host automation on recall, device recovery and backend selection separate.

Decide [Rust source, CHSS and host sessions](design/sdk-baseline.md#three-independent-compatibility-decisions) independently. Keep exact pins until approval. Retain unchanged consumer sources and dependency resolution, independent historical bytes and the writer's project and media for any cross-build host claim. Same-build reopen is not an upgrade test.

After closing M4 core blockers, let real consumer pressure (not only synthetic in-repo probes) drive the first Phase 2 foundation and composition work. No production higher layer is required for M4.
