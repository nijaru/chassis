# Open Design Decisions

This file owns unresolved decisions, not implemented inventories or a second roadmap. [The execution plan](../next-runtime-slice.md) orders work; [validation](validation.md) owns evidence; [the roadmap](../roadmap.md) owns the initial core boundary, stability gates, and possible later extensions. All APIs and CHSS bytes remain pre-alpha.

## Prepared data and background-work lifetime

The [exclusive prepared slot](runtime-services.md#direct-embedding-one-transient-prepared-slot) now defines block-boundary adoption, capacity and invalidation for transient resources in direct embedding. What bounded handoff moves owned objects to and from an audio-owned runtime? Which persisted state changes can adopt live, and how will they publish matching controls and resources without reviving a stale generation? Where is the unload fence when a caller-owned worker finishes late?

Use the resource-backed workload to resolve these questions before choosing a shared mechanism. An executor implementation or general task framework is a separate decision.

## Bounds and failure policy

How should prepared-resource supersession and any larger observation streams report their capacity outcomes? Existing event bounds and [CLAP control reservations/refusal](parameters-state.md#bounded-clap-product-controls) already have explicit policies; preserve them rather than reopening their ownership. Essential events and replaceable observations need not have the same loss/failure policy. Make outcomes visible without realtime logging, blocking, or hidden allocation. Clarify which failures end a run and which permit continued valid processing.

Additional event targeting, portable activity/sleep hints, larger observation streams, and richer I/O policies are not automatic core gates. The supported subset must remain explicit; no silent flattening of note identity, MIDI information, source ordering, or labeled layouts.

## Compatibility and extension decisions

When should the provisional API and CHSS envelope become compatibility promises, and what is their supported scope? Define initial versioned fixtures, migration/resource limits and the compatibility policy before release; retain released-schema fixtures thereafter. Cross-format round trips qualify a later selected adapter, not an obligation to implement another format before core stability.

After the core gates, which narrow extension is worth maintaining? Editor attachment/toolkits, devices/standalone, more plugin formats, graphs/PDC, hosting, and media/offline job infrastructure are candidates, not accepted obligations. Their boundaries must preserve the existing semantic authority, but the core need not implement every subsystem surrounding its consumers.

Before a stable support claim, settle the supported API/platform/format/feature matrix, compiler/version/state policy, production-host evidence and known limits. Version milestones, publication, and commercial/contribution terms remain separate explicit decisions. Do not choose a future crate graph as a substitute for a scope and ownership decision.
