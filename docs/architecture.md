# Architecture

## Scope

Chassis is a modular Rust SDK for signal processing. It provides audio DSP, an audio and event runtime, CLAP export, and tools for media time and control state. A meter works on a slice of samples. An effect can run in an offline tool or a host. Neither requires a Chassis project model, event loop or global engine.

Evaluate changes against callers that enter at different layers:

- **Standalone DSP:** a caller can filter, measure or transform samples without a component, event protocol or scheduler. A caller can [inspect a prepared EQ response](design/equalization.md#frequency-response) without processing samples. The [EQ preview](../crates/chassis-dsp/examples/eq_preview.rs) owns the buffers, chooses block sizes and reconstructs history for a selection.
- **Mixed audio path:** an application can [combine standalone DSP and a managed component](design/composition.md#caller-owned-mixed-path) without wrapping the kernel in a schema. The example owns the scratch, control routing and recovery policy; it does not require a graph.
- **Audiovisual application:** a [visual preset](../crates/chassis-runtime/tests/visual_state.rs) needs no audio processor. The [headless display](design/media-execution.md) uses completed audio measurements at irregular presentation positions. [Independent schedules](design/media-execution.md#independent-schedules) have been simulated, not qualified on live devices.
- **DAW:** the application can schedule independent instances, supply audio, automation, events and transport, and use reported timing to align paths in its own mixer. It owns the session, musical time map, routing edits, scheduling and history on seek. It can use prepared subchains without surrendering control of the rest of the graph.
- **Plug-in:** a single processor can be exported directly. A product can also use a prepared chain internally and report its timing through the outer processor. Neither case requires a project, audio device, file access or offline driver. The format adapter translates host calls; the product chooses its sound and exposed controls.

These are design requirements, not claims of a complete DAW engine or support for loading third-party plug-ins. Keep standalone sample processing usable without any integration. Applications own file and selection policy, media catalogs, musical interpretation, model management, and CLI or agent workflows.

See the [workspace](../README.md#workspace) for available packages, the [qualified baseline](design/sdk-baseline.md) for revision-specific evidence and the [roadmap](roadmap.md) for priorities.

## Layers and packages

| Capability | Owns | Must work without |
| --- | --- | --- |
| Media time | Exact conversion of signed offsets between rational time bases | A running clock, audio runtime or graphics device |
| Semantic controls | Validated descriptors, stable identity, editable values, state admission and migration | Audio topology, a processor or deployment |
| Audio foundations | Sample and buffer operations, time conversions, reusable DSP kernels and measurements | Component identity, activation, persistence or a backend |
| Audio component runtime | One definition and instance, timed controls and events, semantic state, prepared resources and processing | A graph, device, plug-in format, editor or executor |
| Audio composition | Connections between instances, intermediate storage, execution order, event routing and compensation within prepared paths | A project document, device clock or particular scheduler |
| Audio rendering and playback | Feeding sequential blocks, translating positions, managing preparation and reporting completion or failure | An editor or a required plug-in host; offline work also needs no device |
| Integrations | Plug-in export and hosting, devices, media, MIDI and editor attachment, each at its own boundary | Unrelated backends |

These are entry points, not a mandatory stack. The design goal is to compose ordinary DSP without manufacturing component identities or persistent state. Today's [serial chain](design/composition.md#serial-chain) only accepts managed stereo instances. A general execution plan is a proposal, not an SDK facility. Share data contracts where two domains have the same meaning; do not require a universal processor, buffer, graph tick or resource lifetime. An analyzer can consume buffers directly. A plug-in can export one component or use a prepared chain internally. A renderer can drive one instance or a composition. An application with its own engine can stop at any of those boundaries. Dependencies point toward the capabilities used: a format adapter can depend on the runtime, never the reverse. [Package boundaries](design/crate-boundaries.md) follow actual dependency, safety and independent-use needs.

### DSP and analysis

[Coherent test tones](design/measurement.md#coherent-test-tones) use absolute sample positions, so callers can warm up a processor and collect steady-state output on their own schedule. Measure [one calibrated bin](design/measurement.md#single-bin-measurement), [selected harmonics](design/measurement.md#harmonic-distortion) or the [full-band residual](design/measurement.md#full-band-residual) directly from those samples without a generator or processor handle. Before rendering, callers can [locate folded harmonics](design/measurement.md#folded-harmonics) or [check a two-tone pair](design/measurement.md#two-tone-products) for ambiguous product bins. [Paired captures](design/measurement.md#paired-captures) compare one input and output component at a given operating point. [Frequency response](design/measurement.md#frequency-response) and [group delay](design/measurement.md#group-delay) from an impulse work on a caller’s finite capture at arbitrary frequencies without an FFT. The caller drives the processor, chooses the capture length and decides whether the tail is negligible.

A [centered level meter](design/measurement.md#mean-and-centered-rms) separates signed mean from varying signal level without filtering samples. The caller selects the interval and decides whether an offset warrants correction. A [first-order high-pass](design/equalization.md#first-order-high-pass) can reject DC across successive blocks without knowing the recording’s mean. The caller chooses the cutoff and manages one history per channel.

A caller can [encode and decode mid and side](design/stereo.md) on frames or planar blocks. The transform supplies a mono average without deciding channel routing, gain or how to align independently processed paths.

A caller can [locate a known probe](design/measurement.md#probe-alignment) at whole-frame offsets in a recording. For two captures, a caller can [search a bounded range of signed lags](design/measurement.md#bounded-lag-search) or [measure aligned streams](design/measurement.md#zero-lag-correlation) directly. Both searches report competing matches; the caller decides whether alignment is reliable. An [unadjusted comparison](design/measurement.md#render-difference) measures errors between aligned renders without correcting level or polarity. Its [streaming form](design/measurement.md#blockwise-comparison) retains statistics, not the audio or the alignment policy. A [constant-gain fit](design/measurement.md#constant-gain-fit) instead estimates one signed multiplier and measures the remaining error across the window. For a gain-only path, [aligned sample pairs](design/measurement.md#gain-reduction-from-audio) can supply the reduction trajectory without detector access. [Step crossings](design/measurement.md#step-crossings) use one dB reading per frame and caller-supplied endpoints. They measure an observed boundary without needing the detector or assuming an exponential response. [Settling](design/measurement.md#observed-settling) instead requires a minimum uninterrupted run inside a target band through the end of the capture.

[Short-time analysis and reconstruction](design/spectral.md) share finite-stream framing behind the optional `spectral` feature. Independent channels share immutable FFT setup and can reuse one workspace when processed serially. Each channel retains its own history. An analyzer can [predict visitor counts](design/spectral.md#visitor-capacity) before accepting input. A [spectral preview](design/spectral.md#bounded-previews) can bound reads for frame-local edits; it cannot restore stateful processing. A [short reconstruction slice](design/spectral.md#slice-output) is rejected before edits or writes and can be retried. An [analysis visitor error](design/spectral.md#fallible-analysis) or [synthesis sink error](design/spectral.md#fallible-output) ends only the affected stream without rolling back caller-owned writes. Default DSP users do not need an FFT library.

[Short-gap interpolation](design/repair.md) reconstructs only the supplied PCM interval. The caller identifies damage and decides whether to accept a replacement.

Keep numerical operations independent of component metadata. A stateful kernel can own history and scratch without owning a schema. For example, an [external compressor key](design/dynamics.md#external-detection) is a sample or frame; routing a sidechain port to it belongs to the caller. An [integer delay line](design/delay.md) retains past inputs without deciding the mix, reported latency or tail. A [direct FIR filter](design/fir.md) uses that history per stream while independent channels can borrow the same coefficients. [Low-pass design](design/fir.md#blackman-low-pass) writes coefficients into caller storage and returns the alignment delay without preparing a processor. A [complementary split](design/fir.md#complementary-bands) reads the aligned input from the same FIR history. Callers can [fold fixed band gains](design/fir.md#fixed-band-mixes) into one response and inspect [worst-case sample gains](design/fir.md#sample-peak-gain) from the coefficients alone. They choose the gains, headroom and any further band processing. A component adds the lifecycle, automation and persistence needed for reusable deployment. A whole-file measurement can accumulate and finalize outside a callback; it need not simulate an audio output or implement `Process<S>`.

Use slices or arrays when they express the operation. The [planar compressor](design/dynamics.md#planar-stereo) accepts two channel slices and checks their lengths before advancing either channel. Sample access should not require runtime endpoint identities. Justify shared views with callers that need layout, borrowing or alias guarantees those types cannot express conveniently. Keep contiguous access cheap. A fixed-rate insert, a windowed analyzer and a rate converter need not consume and produce the same number of frames or implement a common trait.

Distinguish validated settings, reusable setup, working storage and per-stream history. Separate them in the API when callers need to share setup, change settings or reuse memory. Specify whether a change preserves, transforms or resets history. A delay or FIR can [replace its input history](design/delay.md#priming) from a bounded source slice and a count of trailing silent inputs. That does not establish a general seek operation for recursive processors. Source automation describes requested values; smoothing and transitions belong to the algorithm. For example, a [threshold](design/dynamics.md#threshold-changes) or [ratio](design/dynamics.md#ratio-changes) edit changes the compressor's [static target](design/dynamics.md#static-curve) without replacing detector history. Callers can inspect that curve independently of the current smoothed reduction. [Attack and release edits](design/dynamics.md#timing-changes) change how quickly the detector approaches its target without changing either the curve or the current reduction.

For each kernel, specify input domain, sample and internal precision, error expectations, exceptional values, channel linking, partition behavior and reset. Document setup cost, storage and work bounds separately from measured speed. The [qualification policy](design/validation.md#standalone-dsp-qualification) applies without a deployment adapter.

### Composition and execution

Separate editable intent from prepared execution. The application owns track and clip identities, edits, undo and the source timeline. For independent sources it chooses conversion to a common sample clock, placement, which paths to align, channel layout, pan law and how to sum them. A caller example demonstrates a processing contract; its choices are not SDK defaults. Chassis supplies reusable DSP primitives, block execution, timing information and reset semantics. For example, a caller can use [fixed stereo compensation](design/composition.md#fixed-stereo-compensation) with reported latencies to align two independently processed inputs; the dry/wet merge compensates its own branches, so the caller must not apply that internal delay a second time. Composition resolves connections against accepted ports and activations, prepares routing, scratch and compensation off the callback, and executes ordinary processors. Two uses of the same component need distinct instance identities and histories. A saved component preset is neither a routing document nor a checkpoint of a running plan.

Keep block execution independent of the driver. A prepared path should expose the limits and timing it alone can observe; a caller should not need to reconstruct its topology to schedule it. Reuse [composition contracts](design/composition.md#execution-boundary) across drivers, not a required graph representation. An offline driver must not become the only way to use automation or compensation.

Serial composition runs active stereo instances in order over prepared disjoint scratch and leaves each instance owned by the caller. An explicit chain reset reuses that storage and routing; it does not reactivate instances or roll back a partially completed reset. Prepared paths expose child restart requests without changing latency or scheduling reactivation. The [parallel stereo merge](design/composition.md#parallel-stereo-merge) runs with matched dry compensation in the default runtime. The optional `shared-preparation` feature adds bounded two-branch replacement and off-audio retirement. For a parallel dry/wet merge, align the faster branch to the slower one. If reactivation changes latency, prepare the replacement and matching compensation together. A failed preparation leaves the old plan usable; a successful switch must not mix new latency with old compensation. Retire displaced resources off audio. State explicitly whether histories reset, transfer or overlap. The [live merge fixture](design/validation.md#live-parallel-merge-in-a-direct-embedding) demonstrates a reset, not a gapless graph edit.

The optional [sequential driver](design/composition.md#block-delivery) schedules frame ranges and reports valid output. A caller supplies buffers, invokes ordinary processing and returns the completed tail snapshot. Callers can [size float step scratch](design/composition.md#float-step-capacity) before activation independently of block alignment. Offline and realtime drivers can share [source-to-block ramp projection](design/composition.md#projected-ramp-events) without sharing a scheduler or mutable processor instance. A caller can supply [authored endpoints](design/composition.md#authored-linear-ramps) or a custom source evaluator. A single projected ramp owns its events inline; callers choose whether to borrow them directly or merge them with other events. The driver translates source positions into block-local offsets and supplies transport where known. Keep source time, processing position and latency-adjusted presentation distinct. Compare output for equivalent inputs, history and quality settings; a deliberate offline algorithm change needs its own reference. A seek requires a history policy such as replay or preroll, not just a new timestamp.

The application chooses the render range, latency trimming, tail cutoff and cancellation policy. A driver can feed silence after input ends and report actual progress. It must not assume every tail is finite or add latency to a tail that already includes delayed output. Multi-pass work can analyze first, then feed a computed envelope through sequential processing. Neither random access nor a second processor trait follows from that workflow.

### Integration boundaries

The CLAP adapter uses pinned Clack as its ABI/lifetime trust boundary. Authors can [check audio mappings](design/audio-ports.md#default-effect-convention) without a host; initialization validates the actual instance independently. See [plug-in deployment](roadmap.md#plug-in-deployment) for format priorities. The [wrapper screen](research/vst3-wrapper-screen.md) found timing and failure mismatches. The [native VST3 experiment](design/validation.md#two-vst3-exports) remains outside the SDK.

Keep format, toolkit, device, codec, and OS concepts at their integration boundaries. Do not wrap a dependency merely to hide its name; wrap where Chassis must own stronger semantic or lifecycle guarantees.

### Authoring boundary

[Main-only stereo and static float declarations](design/authoring-api.md#effect-conventions-belong-above-neutral-core) produce ordinary validated descriptors. The application selects a layout at activation; the adapter separately declares stable host identities. A declaration never owns an instance value or a dense handle.

For [linked stereo processing](design/process-buffers.md#linked-stereo-frames), activation determines whether only the main pair is active. The block can then lend a frame transform over the admitted views. The processor owns sample arithmetic and history; keyed and multi-bus processors retain explicit routing.

The [effect authoring redesign](design/effect-authoring.md) targets repeated declarations and buffer handling. Conventional authoring should produce the same component, schema, processor and deployment contracts as explicit authoring. Convenience must not introduce a second lifecycle or state owner. Keep signal kernels independently usable and deployment metadata outside the component. See the [authoring guide](design/authoring-api.md) for implemented APIs.

## Ownership

| Owner | Authority |
| --- | --- |
| `SemanticSchema` / `SemanticState` | Validated descriptors, optional persistence identity and standalone editable values; the caller supplies custom validation and migrations |
| `Component` | Immutable schema, custom-state defaults/validation, state migrations, and activation factory |
| `BoundComponent<C>` | Control-side definition, one immutable schema, and complete state admission |
| `ComponentSchema` | Semantic schema plus audio/event topology and whole-audio-I/O policy |
| `InstanceRuntime<P>` | Validated schema generation, durable parameter/custom state, held external modulation, accepted activation, lifecycle coordination |
| `Processor` | Exclusive active DSP history and prepared resources |
| Deployment/application layer | Host/device/editor/graph orchestration and faithful projections |
| Shared handles | Explicit synchronized observations/publications, not independent semantic state |

Runtime-owned metadata is allowed at setup. Callback identity is dense and schema-local; stable keys, labels, declaration order, Rust names, and backend IDs are not interchangeable. Semantic persistence identity is independent of export identity.

The runtime/schema ownership model is exercised by heterogeneous fixtures. That is evidence against speculative abstraction growth, not a prohibition on refactoring when a concrete client reveals a mismatch. Pre-alpha interfaces are replaceable; maintain no compatibility shims solely because an earlier proof used them.

## Activation and processing

Accept and resolve one whole I/O configuration before creating active resources. Reject malformed or unsupported I/O and a different component binding before activation publishes a processor. Instrument output-only, event-only, multiple buses, sidechain, and different legal layouts are ordinary uses of the same model.

Latency is established and snapshotted for one activation. A change that needs a different activation, including any latency change, requests restart; it does not make new latency authoritative mid-run. The current resources remain valid until the environment completes the lifecycle transition. Tail is a separate completed bound on potential post-input output, not a latency or activity counter; [runtime services](design/runtime-services.md) owns tail and explicit bypass semantics.

Safe buffers preserve exact in-place, disjoint, input-only, and output-only relationships. Every callback covers the accepted endpoint set uniquely and completely. Adapters classify whole-topology aliases before constructing sample references, while host allocation/provenance/concurrency obligations remain explicit. Illegal partial or cross-channel writable overlap is a boundary failure. Bounded copies are acceptable where they simplify ownership; zero-copy is not a goal by itself.

Process modes distinguish realtime, buffered realtime, and offline work. Offline can choose a more expensive deterministic algorithm, but must not depend on wall-clock task races. Random-access or multi-pass workflows may need a separate contract rather than distorting block processing.

Detailed owners: [runtime](design/runtime.md), [component schema](design/component-schema.md), [audio I/O](design/audio-ports.md), [buffers](design/process-buffers.md), and [composition](design/composition.md).

## Parameters, events, and state

Keep durable/base values, automation trajectories, modulation, and effective DSP values distinct. Explicit host ramps are not automatically smoothed. Opted-in global float modulation adds a held plain-unit delta and clamps only the effective value; reset, reactivation, and state load preserve that external signal, while save excludes it. Timed streams preserve offsets and the ordering the source actually supplies; independent streams do not acquire a causal total order merely from equal timestamps. [Plain float step projection](design/composition.md#block-delivery) preserves equal-time edits without consuming the source. Callers own coalescing and seek restoration. [Note routing](design/composition.md#control-note-and-sidechain-routes) translates only semantic note ports. Destination-local controls and MIDI travel in the same process call. Borrowed block-start transport retains independently available musical/sample/second timelines, meter/bar/loop information, pre-roll, and source tempo slope without inventing clocks or an intra-block transport stream.

Parameter domains are independently valid with every admitted custom state; dependent structural values belong together in custom state. [State validity](design/parameters-state.md#state-validity-closure) owns that boundary. State load uses the original bound definition's custom policy and decodes, migrates, and validates a temporary complete candidate before publication. Typed documents are valid at construction, including migration output. Ordinary active custom-state loads request reactivation. Once observed at the process boundary, old resources retain their base/modulation projection and timed controls are checked but withheld until reactivation; desired external modulation still advances independently of saved state; an already-running old-generation block may finish without overwriting desired state. Desired complete state remains saveable while old resources continue processing. An opt-in direct embedding may instead adopt compatible prepared resources and matching complete state together at block admission. Active save captures one completed semantic generation. Newer control/state publication defeats stale realtime completion. Processor history is not persisted merely because it is serializable.

Core and CLAP support native notes/expression, opaque MIDI 1/SysEx, and opaque four-word MIDI 2/UMP envelopes, with bounded shared output and native voice-lifetime feedback. UMP transport preserves numeric words without protocol parsing or conversion. Each deployment must preserve source ordering and map capabilities faithfully or reject unsupported use. Do not silently discard custom state, note identity, modulation, or labeled layout semantics. CHSS bytes and public APIs remain provisional.

Detailed owners: [parameters/state](design/parameters-state.md), [state format](design/state-format.md), [events/transport](design/events-transport.md), and [unresolved decisions](design/open-questions.md).

## Realtime and failure boundaries

Deterministic callbacks have activation-defined resource/work bounds: no heap allocation/deallocation, blocking I/O, contended/unbounded locks, or unbounded queues/retries. Prepare topology/resources away from the callback, publish accepted replacements transactionally, and reclaim replaced large objects off-thread.

Unused editor, worker, telemetry, graph, or device facilities impose no hidden process-time work. Do not add a lock-free framework, unsafe fast paths, custom allocation, SIMD, cache padding, or `no_std` without a concrete requirement and evidence.

`chassis-runtime` forbids unsafe code. Necessary adapter unsafe code must have narrow explicit validity/alias/lifetime/threading invariants and matching verification. Untrusted bytes, host/device metadata, and FFI inputs are validated at boundaries; impossible internal states are bugs, not occasions for silent success-shaped fallback.

Panics never unwind through foreign ABI callbacks. Pinned Clack contains activation/process/reset panics. Failed activation leaves the instance inactive and permits retry. After DSP returns an error or unwinds during processing or reset, the runtime retains the processor for off-audio destruction but refuses further DSP and reset. CLAP also refuses another processing start. Recovery requires deactivation and fresh activation; a block rejected before DSP does not end the activation. The [CLAP failure policy](design/runtime.md#clap-terminal-failure) permits one automatic DSP recovery request per plug-in instance. The host controls reactivation.

Prepared-resource publication, reclamation, tasks, and telemetry are specified in [runtime services](design/runtime-services.md).

## Qualification and evolution

Separate Rust correctness, realtime bounds, format conformance, state/identity compatibility, performance, and production-host support. Historical baselines do not qualify later revisions. The [SDK baseline](design/sdk-baseline.md) defines the qualified M4 consumer boundary. [Validation](design/validation.md) records evidence for each revision.

Development tracks stable Rust and Edition 2024 without a declared MSRV promise. CI's explicit compiler is a validation baseline. Dependency/source changes follow [dependency policy](dependencies.md) and the AGPL/commercial distribution constraints in [licensing](licensing.md).
