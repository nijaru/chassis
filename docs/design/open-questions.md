# Open Design Decisions

This file owns unresolved decisions, not implemented inventories or a second roadmap. [The execution plan](../next-runtime-slice.md) orders work; [validation](validation.md) owns evidence; [the roadmap](../roadmap.md) owns the initial core boundary, stability gates, and possible later extensions. All APIs and CHSS bytes remain pre-alpha.

## SDK boundaries before a source commitment

Use the [consumer probes](../next-runtime-slice.md) to answer these questions. A successful caller can close a question without a new API.

- Can a caller prepare a latency-changing replacement activation for a stateful component without displacing the active plan, losing held modulation or normalized provenance, or breaking instance-bound control tokens?
- Can a caller assemble different processor types and repeat an instance definition without losing typed controls, state isolation, bounded failure handling or explicit teardown? Where, if anywhere, must dispatch become dynamic?
- Which clients need machine-readable units beyond a typed range and product text policy? Which time conversions need more than caller-owned sample indices? Neither question presupposes a universal vocabulary.
- (Phase 2) When two real callers share sample/measurement operations, do ordinary Rust slices suffice or does a shared foundation outside process-block lifetimes earn maintenance?

## Prepared data and background-work lifetime

The [prepared slot and publisher](runtime-services.md#control---realtime-publication) define transient ownership transfer; the [persisted packet](runtime-services.md#persisted-resource-and-state-at-block-admission) defines exclusive live adoption. Before adding shared persisted publication, decide what the block does if cancellation wins after candidate event validation: revalidate against the actual baseline or skip DSP, never mix the two. The native fixture exercises the [unload fence](runtime-services.md#dynamic-library-shutdown-fence). A future worker-enabled deployment must show how it enforces that fence under its own host lifecycle.

Use the resource-backed workload to resolve these questions. An executor implementation or general task framework is a separate decision.

## Bounds and failure policy

How should larger observation streams report their capacity outcomes? The transient publisher already returns explicit backpressure and preserves ownership. Existing event bounds and [CLAP control reservations/refusal](parameters-state.md#bounded-clap-product-controls) already have explicit policies; preserve them rather than reopening their ownership. Essential events and replaceable observations need not have the same loss/failure policy. Make outcomes visible without realtime logging, blocking, or hidden allocation. Clarify which failures end a run and which permit continued valid processing.

Additional event targeting, portable activity/sleep hints, larger observation streams, and richer I/O policies are not automatic core gates. The supported subset must remain explicit; no silent flattening of note identity, MIDI information, source ordering, or labeled layouts.

## Compatibility and extension decisions

The [candidate SDK baseline](sdk-baseline.md) proposes a compiler, targets, host scenarios and public surface. Are the proposed trait obligations, exhaustive recovery decisions and extensible diagnostics ready to support across revisions? Which source and CHSS commitments are ready to approve? Define initial versioned fixtures, migration/resource limits and the compatibility policy before release; retain released-schema fixtures thereafter. Cross-format round trips qualify a later selected adapter, not an obligation to implement another format before core stability.

The roadmap selects VST3 as the next deployment target. The [wrapper screen](../research/vst3-wrapper-screen.md) and [native probes](validation.md#cross-format-differential-gate) inform the projection choice; which native implementation, dependency/packaging route and host/platform matrix can we maintain? Editor attachment/toolkits, devices/standalone, further formats, graphs/PDC, hosting, and media/offline job infrastructure still require separate scope decisions. Their boundaries must preserve the existing semantic authority.

Before a stable support claim, settle the supported API/platform/format/feature matrix, compiler/version/state policy, production-host evidence and known limits. Version milestones, publication, and commercial/contribution terms remain separate explicit decisions. Do not choose a future crate graph as a substitute for a scope and ownership decision.
