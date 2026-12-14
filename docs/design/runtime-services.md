# Common Runtime Services

Status: activation-scoped latency/restart, completed tail metadata, explicit host-bypass controls, and fixed-width coherent `f32` telemetry are implemented. Direct embedding supports transient handoff into an audio-owned runtime and complete persisted adoption under exclusive access. Both reclaim data off-callback. Executor policy remains separate; the public API is not frozen.

## Goal

Provide the shared realtime/control machinery needed to use DSP safely: metadata, controls/observations, and resource preparation/publication/reclamation. The [roadmap](../roadmap.md) defines the initial subset and stability gate; this contract does not commit Chassis to application services or a general-purpose executor.

Each service needs one owner and an explicit lifetime. Components that do not use a capability must incur no hidden task, queue, or observation work.

## Latency

Latency belongs to an accepted/active processing configuration, not to an unconstrained mutable integer on the audio thread.

Use samples as the canonical semantic unit:

```text
LatencySamples(u32)
```

Adapters convert where a backend requires another representation.

If a change requires different host-visible latency, Chassis coordinates the adapter-specific reconfiguration/restart path before the new latency becomes authoritative. Product DSP must not call arbitrary host APIs from `process`.

Prefer stable/worst-case latency across ordinary realtime parameter changes when that is sonically/CPU practical; dynamic latency is a capability, not a convention to encourage.

## Tail

`Processor::tail()` reports `TailLength::FiniteSamples(u64)` or `TailLength::Infinite` at the active sample rate. This is a conservative upper bound on total post-input output, including output delayed by `Processor::latency()`, rather than a countdown of current history or a scheduling/activity hint. Finite zero is the canonical default and does not add latency automatically, so processors with nonzero latency should override `tail()` to report at least `latency()`. Tail remains a separate metadata contract from activation-scoped latency; drivers should not add `latency()` on top of a `tail()` bound that already covers delayed output. Products own any decay threshold used to estimate a finite bound.

`InstanceRuntime::active_tail()` caches the completed activation, successful process, or successful reset result; inactive runtimes return `None`. The realtime-safe hook describes consumed controls/resources, including old resources while reactivation is pending. Validation failure or a panicking hook does not publish a replacement. Query the completed tail before retaining automation endpoints so a hook panic cannot partially commit controls.

CLAP projects a shared atomic snapshot, never a borrow of live DSP. Main/audio queries and synchronous notification re-entry are legal. The initial inactive value is zero; deactivation retains the last published snapshot. Finite lengths below `INT32_MAX` are exact; larger finite values project conservatively to CLAP infinity. Publish activation metadata before a reentrant latency notification, but send tail-change notifications only on an audio callback. Notification debt survives deactivation before processing starts. Compare projected values so indistinguishable oversized lengths do not repeatedly notify.

## Bypass

`ParameterDescriptor::with_bypass()` marks one Boolean parameter explicitly; non-Boolean roles and duplicate bypass parameters are rejected. Names and keys never imply the role. CLAP advertises `IS_BYPASS` with its ordinary stepped `0..1` domain: false/off, true/on.

Bypass is ordinary persistent base state in the existing bounded parameter stream, with sample offsets, source order, completion, and custom-resource gating unchanged. `ParameterEvents::boolean_cursor` supplies allocation-free stepped timing; it does not route audio or change modulation semantics.

Products own transparent copy, latency/tail preservation, crossfades, or custom processing. The exported zero-latency gain fixture uses an immediate unity-gain dry path with its normal subnormal cleanup; the core echo fixture preserves delayed dry audio and existing wet history while stopping new wet injection. Neither algorithm is imposed by the framework. Helpers can graduate after repeated products demonstrate stable semantics.

Host bypass is not the same thing as a product A/B switch, module bypass, or dry/wet control.

## Processing activity hints

Do not make CLAP-style scheduling return values part of the first core `Processor` contract merely because CLAP exposes them. VST3/AU do not share the same model.

Initially, a processor can conservatively remain active. If real products and adapters benefit from a portable activity semantic, define the smallest cross-format abstraction then and let adapters degrade conservatively where unsupported.

## Realtime telemetry

Meters, gain reduction, scopes, analyzers, and diagnostics commonly need audio -> UI/control communication.

`telemetry::F32Telemetry` implements fixed-width latest snapshots with single-attempt nonblocking publication and bounded coherent readers. `Busy` and `GenerationExhausted` reject publication without changing payload or sequence. A stalled writer yields `Contended` after the reader's bounded attempts. Read into scratch storage: an unsuccessful read may have copied unaccepted values, so only a successful generation replaces the last accepted display. Observation loss must not trigger DSP retries or affect essential controls/events. Concurrency, deterministic rejection/contention, and callback allocation/deallocation tests plus a meter fixture cover these boundaries.

Larger ordered streams remain conditional on an analyzer/trace client:

### Latest-value publication

For observations where intermediate samples may be dropped intentionally, such as peak/RMS, gain reduction, voice counts, or counters. Use atomics or another measured constant-time representation whose ownership is explicit.

### Ordered stream publication

For scopes, analyzer frames, or event traces. Use a bounded queue with a policy declared by the producer/consumer contract. Display telemetry commonly drops/coalesces when full; the audio thread never waits for the UI.

Capacity is not an arbitrary magic framework constant. It is selected from the update rate, consumer cadence, payload size, and acceptable loss/latency, then allocated before realtime processing.

## Control -> realtime publication

Structural DSP changes may need prepared non-RT data installed at a block boundary: FIR kernels, impulse responses, wavetables, sample maps, or compiled processing structures.

The preferred shape is immutable prepared data plus a typed publication mechanism. Preparation/allocation occurs off the audio thread; adoption on the processor is bounded.

The design must name:

- who owns the currently active object;
- who owns a pending replacement;
- what happens if another replacement arrives first;
- how an instance generation prevents stale work from publishing after reset/reload/destruction;
- where the replaced object is finally destroyed.

Never let `Arc`/box/reference-count release accidentally perform an unbounded destructor on the audio thread. Deferred reclamation is part of the abstraction, not an afterthought.

Avoid an untyped `Box<dyn Any>` queue as the primary mechanism.

### Direct embedding: one transient prepared slot

A processor can opt into `PreparedProcessor` with a typed `PreparedSlot<R>`. The exclusive owner of its `InstanceRuntime` issues a one-use request ticket, prepares an owned `Box<R>` outside processing, then stages it off-callback. Compatibility must hold for the accepted topology, latency and scratch bounds, and for all admitted control values and DSP history. Only the latest request is authorized; scalar movement does not invalidate it. Rejected or displaced results return to the control owner.

The slot owns one active, one staged and one retired object. At the start of normal DSP, `for_block` sees the current request from the admitted block. It swaps a matching staged object into use only when the retired slot is empty; otherwise it keeps the current resource. The swap invokes no product hook, waits for no worker and destroys no object. If DSP or tail subsequently fails, adoption is not rolled back; abandon the run and reclaim off-callback. Normal endpoint and tail completion still require success.

Accepted complete loads (including identical state), reset and explicit cancellation invalidate pending work without dropping it on a callback. Deactivation destroys the processor and its slots off-callback after callback access ends. Late results are still owned by the worker or caller and cannot target a replacement activation or instance. The owner can retrieve one retired or stale result at a time for reuse or destruction; invalidation leaves the current resource active. A custom-state restart gate still freezes consumed controls and refuses new resource requests.

### Audio-owned runtime: one shared publisher per activation

With `shared-preparation`, the exclusive setup owner can attach a `PreparedPublisher<R>` to an active runtime and then hand the runtime to audio. Use either local staging or a publisher in an activation, not both. Attachment captures the product's immutable compatibility policy; later result checks do not borrow the live processor. Workers carry owned inputs, the request ticket and the result. Only the single control-side publisher can submit.

There is **one outstanding credit** across two capacity-one SPSC slots. Successful staging spends it; taking a return restores it. `Busy` returns both the ticket and the object. A later request can supersede queued work but cannot spend its credit. At DSP entry in an admitted block, `PreparedSlot::for_block` checks at most one queued result: one atomic claim either installs it and sends back the old object, or sends back the unadopted object. The claim is the cutoff for concurrent cancellation or supersession. The return cannot overflow because the producer cannot submit until the previous return has been consumed. The callback does not allocate, release an endpoint, run compatibility policy, wait, or destroy either object.

Reset and every accepted complete load revoke the current ticket; a load that starts the restart gate closes the publisher for that activation. A failed load or a scalar edit does not revoke the request. This does not make `apply_state` concurrent: the owner still needs exclusive non-RT access. Deactivation, destruction, and dropping the publisher close new claims. Outstanding ownership can remain queued when processing stops. End submissions, end process/reset access, and destroy both endpoint owners off audio; do not depend on another callback for reclamation. The embedding must also [fence workers and reclaim their results before unloading code](#dynamic-library-shutdown-fence). Neither a ticket nor a closed publisher is an unload fence.

Both paths above are for **transient** resources only. Never use them to change an object identified by persisted custom state.

### Persisted resource and state at block admission

A direct embedding with a `PreparedStateProcessor` can prepare a whole replacement from a current-schema state document. The usual complete-state validation builds the candidate off audio. The request owns its validated custom entries and a compatibility predicate captured from the accepted activation. A worker prepares the resource from those entries and seals it into the same packet only if it matches and preserves topology, latency, scratch bounds and history compatibility. The processor exposes the actual resource field DSP uses, not a second transient slot that can change behind the saved state.

The embedding passes the ready packet to `process_source_with_prepared_state`. A stale or spent packet does not run DSP. A current packet must pass normal block admission, with parameter events checked against the **candidate** store and its plain-origin baseline. A rejected block leaves the packet available for retry. Successful admission swaps the typed resource, parameter store and custom entries before DSP; the packet now owns the displaced generation. The embedding keeps it alive and reclaims it off audio, even if DSP subsequently fails.

A pending packet does not change save or ordinary processing. Once adopted, the adopted generation is saveable even if DSP or tail fails. Timed endpoints and a new tail still require success. The current held modulation remains separate. Adoption revokes outstanding gesture changes with one serial cutoff; matching Ends remain valid. Reset, explicit cancellation, ordinary accepted load, teardown or a newer request supersedes pending work. A failed activation refuses new preparation and will not run another block to adopt a pending object. Failure closes any attached shared publisher without destroying resources or receipts on the callback. Do not turn a stale worker result into a new load.

This entry point uses exclusive runtime access and does not run alongside an attached shared publisher. It cannot reopen a restart gate. Keep the ordinary load/reactivation path for incompatible replacements and for CLAP. The [persisted table](../../crates/chassis-runtime/tests/support/persisted_table.rs) covers this path; it does not qualify concurrent persisted publication or dynamic-library unload.

## Background preparation

Core resource closure must handle preparation that finishes late, is superseded, or overlaps teardown. An in-repository resource-backed workload can establish that lifecycle without a separate product migration. Preparation algorithms, file decoding/streaming, and a general-purpose task executor are not required core services merely because resources may use them.

Specify result ownership, invalidation, cancellation and teardown before choosing a task abstraction or executor. Caller-owned execution is sufficient for the first proof; no hidden task/executor cost is allowed for components that do not use it.

### No implicit process-global executor

Do not create a process-global fallback thread pool merely because sharing threads is efficient. In a plugin dynamic library, process/module unload, last-instance teardown, callbacks into unloaded code, and worker joining become correctness concerns.

Acceptable future directions include:

- use a host-provided worker/thread-pool capability when its lifecycle contract is sufficient;
- a Chassis module/runtime object whose lifetime is explicitly tied to loaded plugin code and which shuts down only after all instances/tasks are gone;
- an instance-owned worker for a product that explicitly accepts that cost;
- standalone/application-owned execution supplied by the outer application.

The product-facing task API should not require knowing which executor backs it, but Chassis must not hide an executor whose ownership cannot be stated.

### Task generations and cancellation

Every task belongs to an instance/generation. Replacement, state load, deactivation, or destruction defines whether the task remains valid.

A completion must prove it still targets the current generation before publication. Cancellation is not equivalent to guaranteed immediate termination; teardown must remain safe even if a task notices cancellation late.

No task calls directly into freed editor/MainThread/Processor state. Results publish through owned handles/snapshots/messages whose receiver may reject stale generations.

Offline rendering cannot depend on wall-clock races. Data required for deterministic output must be prepared before rendering or behind an explicit non-RT barrier.

### Dynamic-library shutdown fence

The embedding owns the loader reference. It closes new work and ends process/reset access before reclaiming the activation off audio. A worker may finish after that point: join or fence it and dispose of the result, including product destructors, while code is still mapped. Reclaim unread returns and any abandoned input too. End entry through host-owned control threads and let their thread-exit cleanup finish before releasing the loader reference. A stale ticket protects an instance, not the code or allocations a result can still reference.

The [native shutdown probe](validation.md#prepared-resource-shutdown-and-m3-exit--2026-11-30) exercises this order with a late worker and an unread retired object. The host releases its loader reference only after successful teardown. Loader retention, including thread-local retention on macOS, is not a safety mechanism or evidence of physical unload. This probe does not add a CLAP worker or executor.

## Main-thread scheduling

Adapters may expose a semantic main-thread scheduling capability where the host/platform supports it. The adapter owns the definition of the host's legal main/control thread; product code must not guess from OS thread IDs.

Main-thread scheduling is useful for host notifications, editor/control updates, and accepting completed background work into canonical state.

## Diagnostics

Non-RT code can use ordinary structured logging. Realtime diagnostics use preallocated/bounded counters or events and defer formatting/I/O.

Do not synchronously format/log from the audio callback.

FFI adapters need containment for panics or invalid host input so unwinding never crosses a foreign ABI. The exact fallback—silence/discard/status/diagnostic—belongs to the format contract and must be tested.

## Denormals / floating-point environment

Denormal handling may become an optional process guard after cross-platform measurement. It changes execution environment and should not be enabled by folklore.

Likewise, do not use new algebraic/fast-math-style floating point operations merely because current Rust exposes them. Audio DSP that depends on numerical reproducibility or exact transfer behavior needs explicit evidence before allowing reassociation.

## Implementation boundary

Reuse the direct-embedding lifetime contract, not its qualification results, for deployments that let work outlive an instance. Shared persisted publication needs a concrete client before it enters the plan. Executor implementations, analyzer streams, denormal guards, and bypass DSP helpers remain separate decisions.
