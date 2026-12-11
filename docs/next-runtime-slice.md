# Current Execution Plan

Qualify the initial DSP core and test its boundaries with small integration probes before committing to production higher layers. [Architecture](architecture.md) owns the scope; [roadmap](roadmap.md#core-stability-gates) owns the stability gates and deferred extension decisions; [validation](design/validation.md) owns executed evidence. This plan changes sequencing, not current implementation or support claims. APIs and CHSS bytes remain pre-alpha.

## Baseline

Retain the `ComponentSchema` / `InstanceRuntime<P>` / `Processor` ownership split and the runtime-versus-CLAP package boundary. Typed handles, scoped channel views, coherent complete-state publication, native notes/expression, opaque MIDI transport, block-start transport, and activation-scoped latency are implemented. The [fixed-resource subset boundary](design/validation.md#fixed-resource-subset-boundary) and [M1 exit evidence](design/validation.md#fixed-resource-execution-costs-and-m1-exit--2026-11-12) define the qualified baseline and its limits. Their current limitations remain in the matching [design contracts](design/runtime.md); completed qualification belongs to the validation guide rather than a historical completion log here.

Ordinary custom-state replacement uses deferred reactivation and withholds controls from old resources. Direct embedding can adopt compatible transient objects through exclusive access or a bounded publisher. It can also adopt a compatible persisted resource with its matching complete state under exclusive access. The native resource fixture exercises shutdown with a late worker. CLAP still uses reactivation and does not deploy a worker for resource changes. The [pinned Clack audit](research/clack-pinned-adapter-audit.md) remains authoritative; this plan does not authorize a dependency refresh.

## Milestone mapping

[The roadmap](roadmap.md#usable-milestones-within-phase-1) owns each milestone's usable outcome, required slices, acceptance criteria and exclusions. The sections below order the implementation work that reaches those outcomes:

| Milestone | Work in this plan |
| --- | --- |
| M1 — dependable fixed-resource DSP | Step 1, plus the relevant authoring/cost checks in step 4 |
| M2 — complete control handling | Step 2, retaining M1 qualification and extending step 4's workload checks |
| M3 — resource-backed DSP | Step 3, preserving M1/M2 guarantees and applying step 4 to replacement workloads |
| M4 — qualified core baseline | Step 5 and the integrated consolidation from step 4 |

The current target is M4: consolidate authoring and bounded-cost evidence in step 4, then qualify the supported core in step 5. The [M3 direct-embedding exit](design/validation.md#prepared-resource-shutdown-and-m3-exit--2026-11-30) covers bounded resource replacement and the native unload fence. [M2's bounded usable exit](design/validation.md#bounded-clap-product-controls-and-m2-exit--2026-11-13) qualifies prepared mapping, scalar provenance, compact timed trajectories, headless controls and optional instance-lifetime CLAP delivery while retaining M1. Preserve those semantics and declared limits during resource work; helper/model success alone is not end-to-end qualification. Do not wait for M4 to make earlier subsets runnable, testable and documented. Milestone completion does not freeze the pre-alpha API or authorize a version/release.

Implementation planning selects concrete API proposals, test structure, module/file organization and task order within these slices. Resolve consequential semantic choices against the owning contracts and evidence before coding; do not redefine milestone scope, exclusions or acceptance criteria as an implementation convenience. No per-file task catalog or speculative API shape is prescribed here.

## 1. Close state/control validity first

Owners: [parameters and state](design/parameters-state.md#state-validity-closure), [runtime lifecycle](design/runtime.md), and [events/transport](design/events-transport.md).

Preserve the qualified M1 foundation while extending controls and resources:

- Parameter descriptors define independently valid domains; `Component::validate_custom_state` checks custom fields and their relationships. Coupled values belong together in custom state. Preserve complete save/reopen, failure-atomic rejection, frozen consumed generations and desired-versus-applied modulation across replacement; [state validity](design/parameters-state.md#state-validity-closure) owns these rules.
- Keep fixed deployment state-budget admission valid for every admitted parameter combination, not defaults alone. Preserve event/count/byte attempt limits, activation/reset/process failure transitions and off-callback reclamation under the [subset boundary](design/validation.md#fixed-resource-subset-boundary).
- Retain the [Clack stream-ownership correction](research/clack-pinned-adapter-audit.md#state-stream-ownership--reviewed-2026-11-12) and its regressions; mutable I/O must not claim ownership of const host descriptors.

Step 4's useful-DSP comparisons now cover bare kernels, direct runtime and CLAP, including changing multi-parameter base/modulation, event density, focused topology/exact-alias cases and independent versus shared evaluation. Keep their output-equivalence and steady-state-variation preflights when extending the workloads. The [cost evidence](design/validation.md#realtime-allocation-and-performance) supports shared evaluation for common linked-channel controls, not a new helper/indexing requirement or a callback-tail guarantee.

## 2. Finish portable control and processing semantics

Owners: [parameters/state](design/parameters-state.md#trajectory-portability-before-stabilization), [events/transport](design/events-transport.md), and [authoring](design/authoring-api.md).

- Preserve the implemented [timed source-domain contract](design/parameters-state.md#trajectory-portability-before-stabilization) while adding control publication: explicit reseeding after plain-origin edits/loads, ordered mixed-domain points, shared event budgets and successful-DSP/tail coordinate completion. Source adapters must supply their own faithful boundary clipping; dense reference expansion and inverse/text hooks are not an implicit callback path. A VST3 adapter is not required.
- Preserve the implemented [headless control protocol](design/parameters-state.md#product-originated-edits-and-modulation): typed gestures, explicit local/external ingress, latest observations, and stale-but-closable tokens after state load. Its caller-owned synchronous effects are not a shared endpoint or backend delivery receipt. A GUI toolkit or native window is not required.
- Qualify the implemented [optional CLAP controller](design/parameters-state.md#bounded-clap-product-controls) through its [public-entry fixture](../crates/chassis-clap/tests/host_product_controls.rs): one instance-lifetime gesture owner, coherent desired plain/provenance pairs, active/inactive flush and process delivery, stopped processing and pending reactivation. Preserve next-block-only synchronization; no author mapping belongs after DSP/tail completion.
- Retain the implemented failure/capacity policy: reserve essential delivery/closure before acceptance, preserve refused suffixes, suppress only superseded Values, and retain Begin/End debt. Exercise ordinary concurrent load handoff separately from nested reentrant Busy/no-I/O rejection, deferred service after failed/panicking loads, controller disable/closure and empty-queue fault service. Keep stream/validation outside the commit claim and check the first real host offer on a dynamically loaded controller-enabled plugin separately from Rust heap probes. Preserve [versioned ingress](design/parameters-state.md#complete-clap-state-publication) independently of output claims and target completion only at touched base parameters. No audio waits, hidden allocation, or silent success-shaped loss is acceptable. Keep native heap checks, finite Loom models, Miri and packaged format qualification separate.
- Keep unsupported per-note parameter modulation and timestamped transport explicit instead of expanding all event families as a closure requirement.

## 3. Close prepared-resource ownership

Owner: [runtime services](design/runtime-services.md#control---realtime-publication).

Use the in-repository [live table](../crates/chassis-runtime/tests/support/live_table.rs); no external product port is required. The [exclusive slot](design/runtime-services.md#direct-embedding-one-transient-prepared-slot) and [shared publisher](design/runtime-services.md#audio-owned-runtime-one-shared-publisher-per-activation) exercise one bounded swap, backpressure, stale-result rejection and off-callback retirement with a caller-owned worker. Neither path changes CLAP's restart gate.

- Prepare compatible replacements away from the callback and adopt them with bounded work. Keep reactivation for changes that cannot preserve the accepted topology/latency/resource contract.
- Prove ownership of active, pending, superseded and retired data, including full-capacity publication and delayed consumers.
- Reject stale completions across load/reset/deactivation/destruction; define cancellation and module-unload fencing even when workers complete late.
- Reclaim retired data off-thread and make offline preparation explicit and repeatable.

The [persisted table](../crates/chassis-runtime/tests/support/persisted_table.rs) exercises a compatible complete load as one admitted transaction. The [native shutdown probe](design/validation.md#prepared-resource-shutdown-and-m3-exit--2026-11-30) covers late results and unread retirements before loader release. Settle scope for shared persisted adoption against an actual embedding before adding another transport API; CLAP continues to use reactivation. Executor policy remains separate.

## 4. Consolidate authoring and bounded costs

Owners: [authoring](design/authoring-api.md), [buffers](design/process-buffers.md), and the resource/control contracts above.

Apply these checks to each M1–M3 slice, then consolidate across the complete supported subset in M4. Authoring usability and bounded execution costs are not postponed until final qualification.

- Exercise an effect with linked channels/sidechain, an instrument, an event-only processor, and the resource-backed workload through public APIs. Include direct embedding/composition without building a graph subsystem; the [live parallel merge fixture](design/validation.md#live-parallel-merge-in-a-direct-embedding) tests the handoff boundary when a branch changes latency.
- Preserve the [matched control workload checks](design/validation.md#constant-span-cursor-evaluation--2026-11-30), including raw aliases and independent trajectory cursors. Profiling supported reusing known constant intervals inside the existing cursor, not a new span API or event index. Measure ramps separately when changing their evaluation.
- The [stereo in-place helper](design/authoring-api.md#audio-io-and-buffers) removes repeated endpoint setup in direct and device callers. Add further helpers only where they remove repeated DSP plumbing without hiding costs. Kernels such as ramps or meters do not need a component schema; a filter/oscillator/FFT catalog, graph DSL, macros, and an umbrella crate are not completion gates.
- Remove superseded paths, tests and documentation as interfaces change. Pre-alpha compatibility shims are unnecessary.

## 5. Qualify and review the declared core

The core exit target is an SDK downstream developers can ship against, not merely a tested Git pin. M4 covers direct Rust DSP embedding and CLAP plug-in authoring. It does not require device I/O, a scheduler, or a plug-in host, and it is not the endpoint for application support. M4 consolidates the [core stability gates](roadmap.md#core-stability-gates). Keep missing evidence explicit:

- exercise independent Cargo consumers of the same reusable DSP library: direct render/recall without CLAP and native CLAP export without a forwarding component; verify state moves in both directions;
- run current Rust/dependency gates and focused allocation, concurrency, failure and unsafe-boundary checks;
- after adapter changes, rebuild/package all exported fixtures and run the pinned validator plus bounded fuzz;
- rerun the [REAPER smoke](design/validation.md#reaper-786-smoke--2026-11-30) after relevant changes. Keep [processor-requested](design/validation.md#reaper-requested-restart--2026-11-30) and [state-load-triggered](design/validation.md#reaper-state-load-restart--2026-11-30) latency restart separate from one another and from in-process state/publication races. Neither proves gapless live audio;
- record representative performance with exact workloads and conditions, without turning microbenchmarks into cross-framework or production guarantees;
- define the supported Rust API, feature/platform/host and compiler matrix, and verify at least one supported source distribution route from a clean consumer root;
- run the [SDK upgrade rehearsal](design/validation.md#sdk-upgrade-rehearsal) independently of same-revision restore. For the first supported revision, retain the unmodified consumer and component-state fixtures for future candidates. Do not turn pre-alpha revisions into promised baselines;
- review Rust API and state-format commitments separately. Approving a baseline, version, publication, or commercial terms is a separate decision.

## 6. Probe both deployment paths

Before freezing the core, use the [conformance DSP](../examples/clap-conformance/dsp) in both a [VST3 probe](roadmap.md#plug-in-deployment) and a [standalone device probe](roadmap.md#audio-applications). This is one portability experiment; neither probe is a supported production adapter yet.

1. Start from the [shared trim reference](design/validation.md#cross-format-differential-gate): one component definition, stereo signal, CHSS preset, and timed trim sequence, checked through direct offline processing and the actual CLAP entry under two block partitions. Reuse the source trajectory and final state in the remaining probes. CLAP's dense plain steps are an oracle, not a translation strategy. Require exact output where sample representation and operations match; specify tolerances where a path converts samples.
2. On the plug-in side, the [source screen](research/vst3-wrapper-screen.md) rules out the unmodified `clap-wrapper` v0.18.0. The Rust host exercises [native processing](design/validation.md#vst3-audio-processor-probe) and [canonical CHSS save/recall](design/validation.md#vst3-state-stream-probe). A [C++ host/controller probe](design/validation.md#vst3-native-host-restore-probe) tests the first implicit ramp after inactive recall without changing saved plain values or requiring an offset-zero point. This shows that a cooperating host and projection can agree on a new start position; it does not show how a DAW initializes automation on recall. Review exact dependencies and licensing before building a package. Keep layout, active-state/restart, and DAW qualification separate; the local tests do not select a support matrix.
3. The [standalone output probe](design/validation.md#standalone-macos-output-probe) matches the reference on one macOS device, including a controlled mid-ramp stop and resume. Keep offline rendering independent of the device and wall clock. A production route still needs device-change recovery, underrun and latency evidence; the silent probe does not select a backend.
4. Fix actual shared-contract mismatches at their owner; keep host and device limitations explicit at the edge. Use the resulting evidence to select production routes and a platform matrix, not to declare an API or state freeze.

No product migration, version milestone, publication, or deployment is implied by this plan.
