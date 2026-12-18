# Roadmap

The [architecture](architecture.md) defines how the SDK fits together. This roadmap sets priorities and exit criteria. The [execution plan](next-runtime-slice.md) orders current work; [validation](design/validation.md) records what has run. APIs and CHSS bytes remain pre-alpha.

## Phase 1 — finish the shared DSP core

The core is component execution and the difficult machinery around it. It is not a multi-node graph or a complete audio application engine.

| Maintained concern | Initial boundary |
| --- | --- |
| Component execution | Coherent schema, accepted whole-I/O configuration, safe f32/f64 buffers, dense process identities, activation/reset/deactivation, direct embedding and sequential offline use |
| Controls and events | Typed base values and trajectories, explicit modulation, gestures/control origins, source ordering, native notes/expression and opaque MIDI transport; unsupported capabilities remain explicit |
| Semantic state | Complete validated replacement, migrations, coherent save, stable identity, and a save/load contract consistent with admitted control changes |
| Resources | Preparation away from the callback, bounded adoption of compatible prepared data, stale-result rejection, off-thread reclamation, and safe cancellation/teardown; reactivation for incompatible resources |
| Shared services | Bounded control/DSP publication, scalar observations, explicit latency/tail/bypass semantics, and observable overload/failure policies |
| Authoring | Useful typed/scoped access and a small set of workload-backed helpers; lightweight kernels need no component identity or persistence machinery |
| Existing deployment | Maintain CLAP's faithful projection, packaging, validator/fuzz checks, and actual-entry tests while the core evolves |

Not every component uses every service. Optional core capabilities must impose no hidden executor, queue, allocation, or observation work when unused. Resource lifetime/publication is committed core work; a general-purpose executor, disk streamer, FFT backend, and instrument engine are not.

No product migration is required. Per-note parameter modulation, timestamped transport, wider channel-layout families and larger observation streams can remain explicitly unsupported in the initial surface.

## Usable milestones within Phase 1

Deliver these cumulatively: M1 → M2 → M3 → M4. They are functional checkpoints, not version numbers or automatic releases. M4 is reached at `90dd4b6`; the crates and CHSS bytes remain pre-alpha, and evidence remains owned by the design contracts and validation guide.

At every milestone, provide a documented runnable public-API example or existing fixture, focused regression coverage, relevant realtime/resource-bound checks, and explicit supported behavior and exclusions. Reuse valid evidence and existing fixtures; do not create a demo catalog. Keep CLAP actual-entry and packaged qualification current when its boundary changes. Authoring usability, failure behavior, and representative cost checks accompany each slice rather than waiting for M4.

### M1 — dependable fixed-resource DSP

**Usable outcome:** build a basic effect, instrument, or event processor through direct Rust embedding or CLAP, with activation-owned resources and dependable state recall.

Required slices:

- **State/control closure:** accepted edits and automation preserve complete save/reopen and reactivation under the same schema/policy; rejected replacements remain failure-atomic.
- **Lifecycle and failure closure:** validate the supported activation/reset/deactivation and process-failure rules, endpoint completion, and input/output capacity outcomes before calling the subset dependable.
- **End-to-end subset proof:** exercise supported audio/event/control behavior and authoring through existing public-API fixtures, with bounded callback work and no allocation/reclamation regression.

**Exit:** state/control closure holds, supported lifecycle/failure cases are protected, and the fixed-resource examples run with documented limits and revision-scoped qualification. Current CLAP plain-step control and existing declared capabilities remain usable; broader trajectory portability is completed in M2.

**Not required:** compatible resource hot-swapping, new gesture APIs, a GUI, a device backend, or another format. [State validity](design/parameters-state.md#state-validity-closure) defines independent parameter domains and custom-state transactions; completing that slice alone does not finish the milestone.

### M2 — complete control handling

**Usable outcome:** application controls and host automation can drive the M1 processors without each consumer inventing its own state synchronization and notification protocol.

Required slices:

- **Trajectory fidelity:** establish source-domain and block-boundary evaluation with independent reference cases, including nonlinear mapping and the implicit preceding-sample anchor.
- **Control origins and gestures:** implement typed begin/change/end changes, host notification ordering, observation and echo suppression, including stopped processing and pending reactivation.
- **Bounded control delivery:** qualify contention/capacity outcomes and state precedence without callback waits, hidden allocation, or silent success-shaped loss of essential controls.

**Exit:** a headless control fixture and the existing CLAP boundary demonstrate correct origin/gesture behavior, values and trajectories, including state races and declared overload outcomes. M1 behavior remains qualified after any API migration.

**Not required:** an editor toolkit/window, per-note parameter modulation, timestamped transport, or a VST3 adapter. Trajectory representation and control-publication design must be chosen from their contract proofs, not fixed in the roadmap; see [parameters/state](design/parameters-state.md).

### M3 — resource-backed DSP

**Usable outcome:** a processor can replace compatible prepared tables, samples, or kernels while running, without each product rebuilding unsafe lifetime and reclamation machinery.

Required slices:

- **Preparation and adoption:** publish and adopt compatible data with bounded work; retain reactivation for incompatible configuration/resource changes.
- **Supersession and reclamation:** handle full publication capacity, delayed consumers and stale completions while keeping destruction off the callback.
- **Cancellation and teardown:** qualify load/reset/deactivation/destruction and late worker completion, including module-unload fencing and repeatable offline preparation.

**Exit:** an in-repository resource-backed public-API fixture demonstrates replacement, failure, supersession and teardown with ownership/concurrency and callback-bound evidence. M1/M2 state and control guarantees survive those transitions.

**Not required:** a general-purpose executor, decoder, disk streamer, FFT/convolution backend, or production sampler. Resolve compatible-adoption policy and object/result ownership before selecting the mechanism; see [runtime services](design/runtime-services.md#control---realtime-publication).

### M4 — qualified core baseline

**Usable outcome:** consumers can depend on an explicitly declared core surface rather than infer support from individual examples.

M4 covers [direct embedding and CLAP export](design/sdk-baseline.md#two-consumer-workflows). Use the existing processor fixtures and [offline edit and chain tests](design/validation.md#offline-edit-and-stateful-chain-at-7ec480b) to check authoring and execution. Add a case only for a gap in the proposed support boundary.

**Exit:** the [core stability gates](#core-stability-gates) have evidence for the supported configurations, with no unresolved defect blocking those uses. Record unsupported cases and the compatibility decision. A downstream application, Phase 2 services, a stability promise and a release are not prerequisites.

Reached at `90dd4b6` for direct embedding and CLAP export on the [declared targets](design/sdk-baseline.md#compiler-targets-and-hosts). This does not establish a named host session, version or release.

## Core stability gates

Complete these before committing to production higher layers or declaring the initial core stable. Bounded integration probes may expose core changes before that decision:

1. **Consistent semantics.** Resolve known admission/state/resource contradictions. Successful framework-generated state must reload under the same schema and component policy. Define how admitted automation, coupled state, desired controls, and applied resources preserve that property; do not repair invalid state silently at save time.
2. **Portable processing contracts.** Specify trajectory domains and boundary anchors, supported event targeting, layout semantics, offline behavior, and failure transitions. Qualify typed gestures/control origins, observation and echo suppression without a window-system dependency. Use primary format contracts and bounded source-level probes to challenge CLAP-centric assumptions without requiring another production adapter.
3. **Closed resource lifecycles.** Qualify preparation, publication, adoption, supersession, cancellation, deactivation and unload. No last-owner destruction or waiting on the callback; no background result may revive retired instance state. Preparation required for repeatable offline output must not depend on wall-clock races.
4. **Usable, bounded authoring.** Exercise linked-channel/sidechain DSP, typed controls, direct embedding, and a resource-backed processor. Measure realistic parameter/event/channel workloads; document supported budgets and overload behavior rather than equating bounded work with negligible cost. Add helpers only where they remove demonstrated repeated work.
5. **Matching evidence.** Tie each result to its revision and scope. Runtime readiness requires the Rust, dependency, lifecycle, realtime and performance checks. CLAP readiness also requires adapter and package conformance. Only a named-host support claim requires automation, save/reopen, restart and delay compensation in that host. If a host exposes a runtime or adapter defect, reproduce it headlessly where possible and block the affected layer until fixed.
6. **Explicit compatibility decision.** Review the supported API/feature/platform matrix, error and resource limits, state/identity policy, versioned compatibility fixtures, compiler policy, and known exclusions. State the API and wire-format commitments separately. Stability, version milestones, publication, and commercial terms still require explicit decisions.

Completeness is relative to this declared boundary, not every future audio capability. Existing implementations and old tests do not freeze weak interfaces: replace them and migrate all callers while pre-alpha. A contract-level decision remains open until implementation and relevant checks support it.

## Phase 2 — foundations and composition

Phase 2 is the active priority: make Chassis useful as a foundation for diverse audio software, not only single processors. Keep the qualified M4 surface working while extracting reusable DSP, composition and rendering. Design from concrete product-neutral workloads and keep product documents, timelines, transport policy and edit histories in applications.

### DSP and analysis

1. Provide runtime-independent operations for sample/time/level conversion, gain, envelopes, delay and common filtering on caller-owned buffers. Keep measurements usable in batch and streaming form. Start from the existing [measurement contract](design/measurement.md) and expand tests against independent numerical references.
2. Evaluate established FFT, resampling and convolution crates where a concrete kernel needs them. Check numerical accuracy, setup and callback costs, dependencies and distribution terms before selecting an integration. Do not reimplement mature numerical infrastructure without a demonstrated reason.
3. Share operations only when they have the same semantics. An explicit automation ramp and smoothing an abrupt control change remain different operations.

**Exit:** a caller can build an analyzer, effect, instrument, mixer or renderer from these foundations without adopting the component runtime or copying numerical/sample-handling code. Numerical and allocation behavior is tested, and each maintained utility serves an identified audio-software capability.

### Composition and rendering

Start with a serial chain chosen at setup, then a parallel merge with unequal latency. Include routing of audio, events and controls across heterogeneous instance types, state isolation and failure recovery. Add an offline render driver that controls sample positions, latency trimming, final short blocks and draining without a device or wall clock. Expose the same processing description to a streaming caller where it need not pay for live editing, feedback or a thread pool.

Use direct runtime instances and CLAP-backed stages in the checks. Cover sidechains, repeated instances, timed edits, aligned impulses, replacement failure and off-thread retirement. Keep project structure, undo, transport presentation and media decoding outside composition.

**Exit:** a product can compose installed components and render them offline or stream blocks without implementing its own routing, alignment and lifecycle bookkeeping. Callback bounds are qualified separately from offline throughput and project policy.

## Phase 3 — deployment and application services

These are independent support tracks. Maintain CLAP throughout; another adapter need not wait for all of Phase 2. Require a clean external build, a runnable workflow, explicit supported configurations, failure and teardown checks, and upgrade evidence for each claimed compatibility boundary.

### Plug-in deployment

Qualify VST3 next. Compare the [wrapper screen](research/vst3-wrapper-screen.md) and [native probes](design/validation.md#cross-format-differential-gate) against actual automation, state, layout, sidechain, restart and host requirements. Review dependencies, redistribution and packaging before adoption. Add Audio Unit when a selected macOS workflow requires it. Qualify editor attachment, controls, resizing and destruction separately from headless export.

### Audio applications

- **Offline:** drive a complete render from buffers, then add optional media decoding and encoding. Verify sample positions, repeatability, cancellation, progress, explicit tail limits and output length without a wall clock.
- **Playback:** run the same configuration on a real stream. Exercise device and rate changes, underruns, stop, recovery and teardown. Qualify MIDI timestamp translation with a concrete controller or instrument. Target desktop macOS, Windows and Linux only as each route is tested.
- **Hosting:** load a third-party processor only behind a separate integration boundary. Establish discovery, isolation and failure policy, lifecycle, state, latency and editor handling. Exporting a plug-in provides no hosting guarantee.

## Advanced workloads

Use measured limits to decide when to add graph scheduling, feedback, history-preserving edits, parallel execution, media streaming, seeking, caches or range rendering. Specify history reconstruction, memory and I/O budgets, overload and cancellation before supporting those operations. A sequential processor need not implement random access.

## Out of scope

Applications own tracks, clips, arrangements, documents, undo, asset organization, creative decisions and UX. Chassis can provide measurement without choosing mastering targets, and routing without defining a mixer. No general GUI toolkit, graphics engine, exhaustive algorithm catalog, or universal platform and format matrix is planned.
