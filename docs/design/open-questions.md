# Open Design Decisions

This file owns unresolved decisions, not implemented inventories or a second roadmap. [The execution plan](../next-runtime-slice.md) orders work; [validation](validation.md) owns evidence; [the roadmap](../roadmap.md) owns the initial core boundary, stability gates, and possible later extensions. All APIs and CHSS bytes remain pre-alpha.

## Prepared data and background-work lifetime

The [prepared slot and publisher](runtime-services.md#control---realtime-publication) define transient ownership transfer; the [persisted packet](runtime-services.md#persisted-resource-and-state-at-block-admission) defines exclusive live adoption. Before adding shared persisted publication, decide what the block does if cancellation wins after candidate event validation: revalidate against the actual baseline or skip DSP, never mix the two. The native fixture exercises the [unload fence](runtime-services.md#dynamic-library-shutdown-fence). A future worker-enabled deployment must show how it enforces that fence under its own host lifecycle.

Use the resource-backed workload to resolve these questions. An executor implementation or general task framework is a separate decision.

## Bounds and failure policy

How should larger observation streams report their capacity outcomes? The transient publisher already returns explicit backpressure and preserves ownership. Existing event bounds and [CLAP control reservations/refusal](parameters-state.md#bounded-clap-product-controls) already have explicit policies; preserve them rather than reopening their ownership. Essential events and replaceable observations need not have the same loss/failure policy. Make outcomes visible without realtime logging, blocking, or hidden allocation. Clarify which failures end a run and which permit continued valid processing.

Additional event targeting, portable activity/sleep hints, larger observation streams, and richer I/O policies are not automatic core gates. The supported subset must remain explicit; no silent flattening of note identity, MIDI information, source ordering, or labeled layouts.

## Component definition lifetime

Before freezing the authoring API, bind each instance to the definition that admitted its defaults. `InstanceRuntime` currently accepts a component again on load and activation and checks schema equality. An external probe at `68eb3e8` used two definitions of the same Rust type with equal schemas and different immutable validators: loading with the second succeeded, but reactivation with the original rejected the newly stored state. Schema equality cannot establish policy identity.

A candidate is a control-side bound definition and a shared immutable schema-generation token, leaving the active runtime transferable without requiring the component itself to be `Send`. CLAP must derive shared and main-thread state from one definition without moving it onto audio. The pinned Clack exposes `PluginInstance::new_with_initializer` for splitting these owners during CLAP init; evaluate it before changing Clack or adding a thread-safety requirement. A definition should not be interchangeable just because another one declares the same descriptors.

## Compatibility and extension decisions

When should the provisional API and CHSS envelope become compatibility promises, and what is their supported scope? Define initial versioned fixtures, migration/resource limits and the compatibility policy before release; retain released-schema fixtures thereafter. Cross-format round trips qualify a later selected adapter, not an obligation to implement another format before core stability.

After the core gates, which narrow extension is worth maintaining? Editor attachment/toolkits, devices/standalone, more plugin formats, graphs/PDC, hosting, and media/offline job infrastructure are candidates, not accepted obligations. Their boundaries must preserve the existing semantic authority, but the core need not implement every subsystem surrounding its consumers.

Before a stable support claim, settle the supported API/platform/format/feature matrix, compiler/version/state policy, production-host evidence and known limits. Version milestones, publication, and commercial/contribution terms remain separate explicit decisions. Do not choose a future crate graph as a substitute for a scope and ownership decision.
