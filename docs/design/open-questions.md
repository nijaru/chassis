# Open Design Decisions

These are unresolved design questions, not a backlog. Follow the [roadmap](../roadmap.md) and [current task](../next-runtime-slice.md) to decide which ones need answers now.

## SDK boundaries beyond the reviewed consumers

The [consumer review](validation.md#offline-edit-and-stateful-chain-at-7ec480b) covers a closed set of stages and a serialized replacement with reset histories. Reopen dispatch or activation design if a caller needs an open set of types, edits during preparation without a caller-owned revision check, or continuous history across a switch.

The [mixed examples](composition.md#caller-owned-mixed-path) combine a standalone kernel and managed component without a dummy schema, including compensation and recovery after partial history advancement. [One ordered stream](composition.md#ordered-mixed-steps) suffices for bounded steps. The [held-gain trial](validation.md#held-gain-trial) avoided repeated cursor queries on event-free blocks without changing admission. The evidence is specific to a single f64 control; it does not establish a general constant-trajectory API. Which decisions can offline and streaming callers share without imposing a timeline, device clock or edit model?

## Prepared data and background-work lifetime

The [prepared slot and publisher](runtime-services.md#control---realtime-publication) define transient ownership transfer; the [persisted packet](runtime-services.md#persisted-resource-and-state-at-block-admission) defines exclusive live adoption. Before adding shared persisted publication, decide what the block does if cancellation wins after candidate event validation: revalidate against the actual baseline or skip DSP, never mix the two. The native fixture exercises the [unload fence](runtime-services.md#dynamic-library-shutdown-fence). A future worker-enabled deployment must show how it enforces that fence under its own host lifecycle.

Use the resource-backed workload to resolve these questions. An executor implementation or general task framework is a separate decision.

## Bounds and failure policy

Which larger observation streams may replace old values, which require backpressure, and which failures invalidate continued processing? Distinguish these from the existing [CLAP control reservations and refusal policy](parameters-state.md#bounded-clap-product-controls).

## Compatibility and extension decisions

For the [reviewed M4 surface](sdk-baseline.md#three-independent-compatibility-decisions), which trait obligations, exhaustive recovery decisions and diagnostics can we preserve across revisions? Which CHSS readers, migration paths, fixtures and limits can we support independently of Rust source compatibility? A named-host session requires separate evidence.

For VST3, which implementation, dependency and packaging route can preserve the shared semantics, and which host/platform matrix can we maintain? Compare the [wrapper screen](../research/vst3-wrapper-screen.md) with the [native probes](validation.md#cross-format-differential-gate).
