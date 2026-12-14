# Runtime Ownership Model

Status: `InstanceRuntime<P>` is the durable format-independent authority for one component instance. It owns one validated `ComponentSchema`, canonical mutable semantic state derived from that schema, and the active processor lifecycle. The proof-era constructor, endpoint-identity, audio-policy, metadata-ownership, and duplicate state-identity migrations are complete; exact public API spelling remains pre-alpha while the remaining cross-cutting audio contracts are finished.

## Runtime roles

```text
Component
  immutable component definition / processor factory
  constructs one coherent ComponentSchema

BoundComponent<C>
  owns the control-side definition, immutable schema, and admitted defaults

ComponentSchema
  semantic state identity/version when identified
  owned-capable audio-port schema
  whole-component AudioIoPolicy
  owned-capable event-port schema
  parameter schema
  stable -> dense setup identity resolution

InstanceRuntime<P>
  shared validated ComponentSchema
  durable ParameterStore derived from that schema
  durable validated custom semantic state
  instance-lifetime held external modulation (not persisted)
  optional headless gesture metadata (not persisted, separate from ParameterStore)
  active/inactive lifecycle
  accepted active I/O configuration
  activation-scoped LatencySamples
  completed active TailLength snapshot
  optional active Processor

Processor
  exclusive mutable realtime DSP history/resources while active
  caches dense process-time identities/resources established before processing
  reports activation latency and current conservative tail bound

Process<S>
  sample-representation-specific processing over borrowed ProcessBlock<'_, S>
  returns Result<(), ProcessError>

Deployment publication bridge
  adapter-only when host object lifetimes require cross-domain synchronization
```

Each mutable semantic guarantee has one authority. Host/shared/editor representations are synchronized projections, not independently mutable second owners.

The optional synchronous [control protocol](parameters-state.md#product-originated-edits-and-modulation) borrows the canonical desired store. Its ledger survives reset/reactivation and stays outside the store moved to frozen DSP on a custom-state load. Successful complete replacement revokes old gesture changes but keeps matching closure authority. It creates no process-time scan, notification queue, or host callback.

## Schema ownership

`ComponentSchema` is the immutable authority for one component generation. It validates and owns the audio/event/parameter schemas and whole-audio-I/O policy together rather than allowing independently evolving metadata families.

Persistent/setup identity and process-time identity are separate:

```text
AudioPortKey       -> AudioPortIndex
EventPortKey  -> EventPortIndex
ParameterKey  -> ParameterIndex
```

Stable keys belong to schema, persistence, host mapping, tooling, and author-facing lookup. Audio/event keys and display metadata can be borrowed static data or runtime-owned metadata. Dense indices are schema-local process/setup projections and are never persistence identity.

`ComponentSchema::unidentified()` is an intentional identity-free form for transient/embedded components that do not persist semantic state. Deployments that save state may require an identified schema at their boundary.

The schema/runtime model is now exercised directly by conventional effects, zero-audio event processors, instruments, multiple output buses, multiple legal layouts with sidechain, runtime-owned hosted metadata, and CLAP deployment. Those proofs did not require parallel component lifecycles or a more general I/O-policy language.

## Construction and activation

The preferred format-independent path is:

```rust,ignore
let bound = BoundComponent::new(component)?;
let mut runtime = bound.instantiate();
runtime.activate(&bound, process_config, requested_audio_io)?;
```

`BoundComponent::new` captures the component schema and admits the complete defaults once. It derives the base store from the schema's parameter descriptors, canonicalizes `Component::default_custom_state()`, and calls `Component::validate_custom_state()`. This also applies to identity-free components. `instantiate()` creates an independent inactive runtime from these defaults without invoking product policy again. Stores share the validated immutable descriptors and their lookup; current values and endpoint scratch are independent. [State validity](parameters-state.md#state-validity-closure) owns the rule that every descriptor-valid parameter combination remains valid with every admitted custom state.

Activation then:

1. checks that the supplied binding owns the runtime's captured schema allocation, not merely an equal schema;
2. validates and resolves the proposed structural I/O configuration against that schema and checks its whole-I/O policy;
3. prepares channel-validation scratch and constructs `ActivationConfig` from the resolved configuration and captured schema;
4. calls `Component::activate(config, parameters, custom_state)` with already admitted state;
5. snapshots latency and tail, then publishes the active child and its accepted configuration together.

Preparation may fail for operational resource/configuration reasons, not to reject an otherwise admitted semantic parameter/custom combination. A failed activation never publishes a partial active child. Executable negative-space coverage verifies failure leaves the runtime inactive, preserves durable state, and permits later successful activation.

The runtime retains the schema allocation, not the definition or a borrow of it. A deployment may transfer the active runtime and processor without requiring `Component: Send`. Construction, complete loads, prepared-state admission, and activation borrow the binding off audio. The pointer check and reference-count changes are not part of block processing.

## Semantic state identity

Complete runtime state derives semantic identity and schema version from the owned `ComponentSchema`:

```text
ComponentSchema
  StateIdentity
    ComponentId
    StateSchemaVersion
         |
         v
InstanceRuntime state save/load/migration
```

Runtime-level complete-state operations have one identity authority and do not accept duplicate product identity/version arguments:

- `state_document()`;
- `encode_state(...)`;
- `apply_state(...)`;
- `apply_state_bytes(...)`.

The old runtime `*_for_product`, parameter-only state export/load, and duplicate load-error surfaces are removed. `ParameterStore` exposes typed controls, not a competing persistence API or component identity authority.

State identity is semantic persistence identity. CLAP IDs, VST3 class IDs, Audio Unit identifiers, executable/bundle IDs, display names, and vendor strings are deployment metadata and must map explicitly rather than being silently reused as semantic state identity.

## Durable state

Normal project/preset load is complete transactional replacement:

```text
bytes
 -> bounded decode
 -> adjacent state-schema migrations
 -> temporary complete parameter candidate
 -> temporary canonical custom-state candidate
 -> framework validation
 -> component validation of custom-state invariants
 -> publish both together
```

Any failure leaves live parameter/custom state and restart status unchanged. Typed documents cannot contain non-finite floats or invalid choice identifiers, including migration output.

Complete loads reject a foreign binding before decoding, running migrations, or checking a candidate; `state_migrations()` supplies adjacent migrations rather than the loader supplying a separate policy. Defaults are construction input, not missing-field recovery: a current-schema load must remain complete, and migrations explicitly introduce new required fields.

An ordinary load that changes active custom state moves the first pre-load parameter store and snapshots its consumed modulation off-thread into one activation-owned frozen control projection, then requests reactivation. Until deactivation, `ProcessBlock` receives that projection and no parameter trajectories. Original event bounds/domains are still checked; notes, MIDI, transport, and audio continue. Base events are discarded without durable endpoint completion; accepted modulation endpoints update only the desired held signal for reactivation. Later loads and direct control edits affect saveable desired state only. Reset, repeated loads, and state reversion cannot refresh or release the frozen projection. Deactivation reclaims it with the old resources off-callback; reactivation validates/prepares the latest desired state.

This intentionally ignores base automation for as long as the environment defers restart, while retaining desired modulation independently. Freezing base values while forwarding automation would mix old resources with newly consumed controls. Parameter-only loads before this gate remain block-visible without an automatic runtime restart. Processor-originated restart requests retain their existing parameter/automation behavior; they do not activate the custom-state gate.

Persistent state is semantic versioned data, not Rust object layout or transient DSP history.

## Activation-scoped latency

`LatencySamples` is a sample-count newtype. `Processor::latency()` defaults to zero and is queried once after successful processor construction.

The runtime snapshots latency rather than querying mutable processor state during processing. This gives deployment adapters/graphs a stable value for one active lifetime and prevents externally visible latency from drifting without the lifecycle transition needed to rebuild compensation/execution plans.

A processor whose lookahead, convolution, oversampling path, or other activation resource changes latency establishes the new value during the next activation. `Processor::restart_requested()` signals that the active resources are no longer the desired generation while requiring the current processor to remain valid until replacement. The runtime latches that signal on block completion; reading it never enters the processor.

Tail is separate: `active_tail()` exposes the last completed activation/process/reset bound, or `None` while inactive. It follows consumed controls/resources rather than desired replacements. [Runtime services](runtime-services.md#tail) owns its reporting and deployment contract.

## Audio configuration and process endpoints

Stable audio configuration is selected while inactive from `AudioPortKey` + layout metadata and accepted by the schema-owned `AudioIoPolicy`. Dense `AudioPortIndex` is the process-time identity.

The runtime resolves stable keys to dense indices once and owns a `ResolvedAudioIoConfiguration` for the active lifetime. `InputEndpoint` / `OutputEndpoint` carry only `AudioPortIndex` + channel:

```text
InputEndpoint
  AudioPortIndex
  channel

OutputEndpoint
  AudioPortIndex
  channel
```

Before product DSP runs, `InstanceRuntime` rejects callback endpoints that:

- target an unknown or inactive audio port;
- use the wrong input/output direction;
- name a channel outside the active layout;
- repeat an endpoint, omit an active endpoint, or supply a view with no endpoints.

Activation prepares reusable endpoint-coverage scratch. Every accepted view consumes at least one unique endpoint, bounding validation traversal by the accepted whole configuration; callback frame/event bounds are rejected before that traversal. Silent channels are explicit views, not omitted endpoints.

Adapters creating safe process views remain responsible for their own raw pointer, aliasing, null-buffer, and format-specific proofs before core receives the views. The semantic endpoint legality contract itself is format-independent and activation-owned.

A source must repeat the same finite topology and dimensions across traversals. The current runtime traverses it once for complete endpoint coverage and again for block dimensions/processing. Keep that simple bounded behavior until representative measurement justifies a combined execution plan or stronger source-qualification API.

## Processing

`Processor` exclusively owns mutable active DSP history such as filters, delay lines, envelopes, lookahead buffers, oversampling state, models, and scratch.

`ProcessBlock<'a, S>` borrows:

- callback frame count and process mode;
- canonical consumed base parameter state and held modulation baseline;
- sample-accurate bounded parameter/note/event sources;
- transport/process context;
- one borrowed object-safe `dyn ProcessBufferSource<S>`, lending a scoped iterator through `with_channels` for cross-channel DSP, or uniform views through `for_each_channel` / early-stopping `try_for_each_channel`;
- one optional caller-owned bounded note/MIDI output sink, shared by native notes, MIDI 1/SysEx, and opaque MIDI 2/UMP.

Adapters/embeddings prove raw pointer/alias facts before safe channel views enter core. Setup owns stable-to-dense endpoint translation and whole-I/O policy acceptance. Callback code consumes pre-resolved dense identities without callback-owned channel vectors or stable-string lookup.

Outside the pending custom-state gate, successful DSP retains final automation points as durable parameter values. Event-free blocks, state export, and reactivation use those completed values. Normalized-event admission prepares mapped endpoints in reusable scratch without changing canonical values. The runtime samples tail and latches DSP restart requests before retaining endpoints; completion calls no user mapper. Source ramps remain block-local; sources supply clipped continuation points.

A block rejected before product processing can be retried. A returned `ProcessError` or an unwind from product processing, reset, or their metadata hooks ends the activation. No endpoints or new tail are published for that failed operation; audio, DSP history, and already delivered output are not rolled back. `check_processing()` distinguishes an inactive runtime from a failed activation. Further blocks, reset, and CLAP processing starts cannot re-enter product code. Save and deactivation remain available. Resources stay owned until control-side reclamation; a fresh activation starts a new run. The core does not catch unwinds.

A direct embedding may pass a [prepared persisted replacement](runtime-services.md#persisted-resource-and-state-at-block-admission) to the shared block admission code. The runtime validates events using that candidate's endpoint scratch and swaps the whole generation before DSP. Admission failure keeps the old state and resource; DSP or tail failure after the swap keeps the accepted load but completes no timed endpoints.

`crates/chassis-runtime/tests/realtime_alloc.rs` mechanically checks post-activation allocation/deallocation with float/integer/boolean/choice completion, including choice replacement after control edits and state loading. Full adapter-path allocation/work and performance evidence remains separate.

## Deployment state publication

Persistent/authoring identity is `ParameterKey`; realtime identity is schema-local `ParameterIndex`.

CLAP host lifetimes split durable shared/main-thread desired state from the active audio processor. The adapter owns the desired parameter/custom-state projection. Activation seeds a fresh runtime with the already admitted immutable custom payload and synchronizes controls for the matching epoch. It neither builds a state document nor calls custom policy again. This is deployment plumbing, not a second core state authority.

The bridge composes targeted local plain/coordinate pairs and complete-state replacements with versioned per-parameter ingress under independently serialized source sequences. Per-cell revision selection and the custom-resource epoch form one coherent view: later replacements supersede earlier ingress, while later flush sets remain visible without another audio callback. A local scalar edit does not overwrite unrelated ingress or advance the full-load cutoff. Coordinates remain transient. Custom payload ownership stays behind a control-only mutex; callbacks read only fixed-width metadata and never adopt or reclaim payloads. Realtime publication is nonblocking and snapshots have a fixed retry bound. Non-realtime query/save/activation capture that same completed view; no source gate spans a foreign callback. Terminal publication faults prevent processing/reactivation, and interrupted writes cannot become saveable completed state.

A separate bounded scalar projection retains global modulation across CLAP runtime lifetimes; it is excluded from state publication and survives a rejected base completion. It is seeded only after a matching readable base/custom generation, so old resources cannot consume newer desired modulation. Flush updates that desired projection without directly mutating active DSP.

CLAP projects completed pairs only for parameters touched by base events, rather than replaying automation or publishing unrelated parameters. Publication uses the generation actually synchronized before processing, so newer control/state publication defeats stale completion. The private runtime remains the consumed DSP replica until next-block synchronization; no forward mapping occurs after DSP/tail completion. A changed custom epoch gates parameter synchronization and automation until deactivation; desired replacements remain saveable while old resources continue. An already-running old-generation block may finish and establish the frozen local baseline, but cannot overwrite the replacement. Snapshot contention withholds trajectories for that block without permanently latching the gate. [Parameters/state](parameters-state.md#complete-clap-state-publication) owns the full concurrency contract.

CLAP load decodes and admits state directly through `BoundComponent::decode_state`. The adapter projects the result into native scalar values and retains the admitted custom payload without cloning its entries. No temporary instance or document round trip is needed. Shared creation and complete loads enforce the deployment's [save-capacity admission](state-format.md#adapter-behavior). During plugin init, one main-thread binding seeds both the scalar cells and custom payload directly from its admitted defaults. This initial generation is not a preset load. The adapter retains the same immutable schema for metadata and save identity; only state admitted by the original binding can be projected for load. The main thread keeps that binding for load and activation. The shared projection never owns the product definition. Unsupported event dialects or unrepresentable port mappings still fail explicitly.

The optional [CLAP controller](parameters-state.md#bounded-clap-product-controls) and its single value-free gesture owner/outbox live with the instance, not the active runtime. Main-thread admission reserves closure capacity; process/flush drains are bounded and retain refused output. A prepared non-realtime load registers and waits for one in-flight output offer at commit while new audio offers defer. A same-thread offer suspended on the target instance or borrowed controller metadata rejects reentrant load before I/O. No source gate spans foreign calls. Main-thread wake/flush requests occur after mutable metadata borrows are released. Controller panic and terminal publication faults disable the driver and settle reserved Ends, including empty-queue/live-gesture faults; no damaged controller is resumed.

## Deactivation and teardown

Deactivation removes and destroys active processor/resources only after the deployment contract has ended process/reset access. Durable semantic state, held external modulation, and immutable schema remain for later activation. Active I/O, latency, and the core tail snapshot disappear with the active child and are recomputed on the next activation.

The optional [prepared publisher](runtime-services.md#audio-owned-runtime-one-shared-publisher-per-activation) shares transient resources, not mutable runtime or semantic state. Its embedding ends submissions and process/reset access and destroys both endpoints off audio. Workers and the code they execute require the separate [unload fence](runtime-services.md#dynamic-library-shutdown-fence). Editors, device callbacks, graphs, and any general task service likewise need explicit shutdown owners.

## Failure rules

- invalid complete component schema fails at binding;
- a foreign definition binding fails before product activation or state replacement;
- malformed structural I/O or an unsupported whole-I/O configuration fails before product activation;
- product activation error remains distinct from framework validation error;
- failed activation publishes neither processor nor latency/tail metadata;
- callback dimensions, parameter/note/MIDI events and payload bounds, and dense audio endpoint legality are validated before product DSP;
- complete state replacement is failure-atomic;
- no panic may unwind through a format FFI boundary.

Core callers that catch a panic from active DSP, reset, or its tail hook must abandon that active processor; containment does not restore its history.

CLAP's void reset callback cannot report failure directly. Its adapter marks the activation unusable before entering reset, clearing that mark only after reset and completed-tail publication succeed. A contained unwind leaves subsequent reset calls inert and start/process calls failing without product DSP entry. No processor is reclaimed on the callback; deactivation and fresh activation provide recovery. A reset or its tail hook panicking before completion retains the last published tail snapshot.

## Remaining runtime/core freeze gates

The [roadmap](../roadmap.md#core-stability-gates) owns the declared initial boundary and its stability gates; [the execution plan](../next-runtime-slice.md) orders remaining work. The [state-validity contract](parameters-state.md#state-validity-closure) now separates independent parameter domains from custom-state validation. Retain M1 lifecycle/failure and capacity guarantees while qualifying each later slice; prepared adoption is implemented for transient ownership transfer and for exclusive live persisted replacement. The [native probe](validation.md#prepared-resource-shutdown-and-m3-exit--2026-11-30) qualifies the direct-embedding unload pattern, not a CLAP worker integration. Shared persisted publication remains separate. The ownership migration is complete; the core is not yet stable.

Retain `ComponentSchema` / `InstanceRuntime` ownership unless a concrete correctness or authoring mismatch calls for change. Established source contracts and focused in-repository workloads are enough to establish that mismatch; a named product is not required. Per-note parameter modulation, richer I/O policies, graphs, devices, and editor rendering need not be implemented to stabilize the explicitly supported core subset. Pre-alpha interfaces remain replaceable, with callers and contracts migrated together.
