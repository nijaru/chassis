# Open Design Decisions

These are unresolved design questions, not a backlog. Follow the [roadmap](../roadmap.md) and [current task](../next-runtime-slice.md) to decide which ones need answers now.

## SDK boundaries beyond the reviewed consumers

The [consumer review](validation.md#offline-edit-and-stateful-chain-at-7ec480b) covers a closed set of stages and a serialized replacement with reset histories. Reopen dispatch or activation design if a caller needs an open set of types, edits during preparation without a caller-owned revision check, or continuous history across a switch.

Which routing or rendering decisions can offline and streaming callers share without imposing a timeline, device clock or edit model?

## Prepared data and background-work lifetime

The [prepared slot and publisher](runtime-services.md#control---realtime-publication) define transient ownership transfer; the [persisted packet](runtime-services.md#persisted-resource-and-state-at-block-admission) defines exclusive live adoption. Before adding shared persisted publication, decide what the block does if cancellation wins after candidate event validation: revalidate against the actual baseline or skip DSP, never mix the two. The native fixture exercises the [unload fence](runtime-services.md#dynamic-library-shutdown-fence). A future worker-enabled deployment must show how it enforces that fence under its own host lifecycle.

Use the resource-backed workload to resolve these questions. An executor implementation or general task framework is a separate decision.

## Bounds and failure policy

How should larger observation streams report their capacity outcomes? The transient publisher already returns explicit backpressure and preserves ownership. Existing event bounds and [CLAP control reservations/refusal](parameters-state.md#bounded-clap-product-controls) already have explicit policies; preserve them rather than reopening their ownership. Essential events and replaceable observations need not have the same loss/failure policy. Make outcomes visible without realtime logging, blocking, or hidden allocation. Clarify which failures end a run and which permit continued valid processing.

Additional event targeting, portable activity/sleep hints, larger observation streams, and richer I/O policies are not automatic core gates. The supported subset must remain explicit; no silent flattening of note identity, MIDI information, source ordering, or labeled layouts.

## Compatibility and extension decisions

For the [reviewed M4 surface](sdk-baseline.md#three-independent-compatibility-decisions), which trait obligations, exhaustive recovery decisions and diagnostics can we preserve across revisions? Which CHSS readers, migration paths, fixtures and limits can we support independently of Rust source compatibility? A named-host session requires separate evidence.

VST3 is the next format under consideration. The [wrapper screen](../research/vst3-wrapper-screen.md) and [native probes](validation.md#cross-format-differential-gate) inform the projection choice; which native implementation, dependency/packaging route and host/platform matrix can we maintain? Editor attachment/toolkits, devices/standalone, further formats, graphs/PDC, hosting, and media/offline job infrastructure still require separate scope decisions. Their boundaries must preserve the existing semantic authority.
