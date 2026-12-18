# SDK baseline

**Pre-alpha; M4-qualified at `90dd4b6`.** This is the supported core boundary for that revision, covering direct embedding and CLAP export. Pin an exact Git commit and keep the consumer lockfile. The M4 scope does not authorize a release or a host-session compatibility claim. See [qualification evidence](validation.md#pre-release-qualification-scope) and [the execution plan](../next-runtime-slice.md).

M4 covers component authoring, direct execution and CLAP export. The [wider SDK design](../architecture.md#layers-and-packages) does not extend that boundary to a numerical library, composition API, rendering service or backend. The initial `chassis-dsp` peak and RMS meters are later pre-alpha work outside the M4 commitment. The [consumer probes](validation.md#offline-edit-and-stateful-chain-at-7ec480b) exercised caller-owned rendering and composition.

## Two consumer workflows

| Consumer | Candidate contract | Outside the contract |
| --- | --- | --- |
| Rust application or library | Depend on `chassis-runtime` alone. Bind a component, activate it, process caller-owned buffers and timed events, save and reopen state. Run sequentially offline or inside a caller-owned realtime loop. | Device and file I/O, graph scheduling, a worker pool, random-access rendering and application documents. |
| CLAP author | Put the same DSP library behind a `chassis-clap` export at the **same commit**. Build a native, single-component package with explicit deployment IDs. Exchange complete component state with the direct runtime. | A plug-in host, editor toolkit, signing, installers, other formats or a guarantee that arbitrary hosts behave alike. |

Start with [embedded gain](../../crates/chassis-runtime/examples/embedded_gain.rs) or [build the shared effect outside the workspace](authoring-api.md#build-and-package-a-clap-plug-in). The candidate distribution route is Cargo Git dependencies, including the [reviewed Clack sources](../research/clack-pinned-adapter-audit.md). Neither a registry release nor downstream Cargo patches are required. [Licensing](../licensing.md) is a separate constraint on distribution.

## Rust source boundary

The candidate covers the public API of both crates, including re-exports, trait obligations, errors and feature-dependent items. The CLAP entry exposes two precision choices. The plugin marker and shared, main-thread and audio-thread implementations are private. Use the entry macro, not a second Clack dependency. The macro and the entry's implementation of Clack's `Entry` trait are integration points; replacing Clack still requires a downstream build and format qualification.

**Implementor contracts.** The runtime extension points are `Component`, `Processor`, `Process<S>`, `FloatMapping`, `ParameterControlPolicy`, `StateMigration`, `PreparedProcessor`, `PreparedStateProcessor`, `ProcessBufferSource`, `MidiEventSource` and `EventSink`. The adapter adds `ClapExport` and `ClapController`. Treat new required members, tighter bounds and changes to callback obligations as breaking. A CLAP processor must be `Send + 'static` and implement the requested sample precisions. Its component and controller need not move to audio.

**Error matching.** Keep the outer recovery decisions exhaustive: callers must distinguish a rejected block from a failed processor, backpressure from a closed publisher, and a refused edit from a faulted instance. The extensible diagnostics are `AudioEndpointError`, `ProcessBlockError`, `BufferAccessError` and `ProcessError`. Match those with a fallback that preserves the enclosing failure. A new reason for processor failure must never cause a caller to resume damaged DSP. Adding a variant to any remaining exhaustive enum requires a source compatibility review.

| Area | What a consumer should be able to rely on |
| --- | --- |
| [Definition and execution](runtime.md) | `Component`, `BoundComponent`, `InstanceRuntime`, `Processor` and `Process<S>` share one lifecycle across effects, instruments and event-only components. Activation fixes whole I/O, frame bounds and latency. Tail and restart requests are separate from latency. |
| [Audio](process-buffers.md) | `f32` and `f64` where implemented; mono, stereo and discrete layouts; exact in-place, disjoint, input-only and output-only views. Stereo rendering and paired sample transforms use the same block rules. No inferred speaker labels or partial writable overlap. |
| [Controls and events](parameters-state.md) | Typed parameters, plain and normalized trajectories with explicit source anchors, opted-in global float modulation, gestures and observations. Preserve [source ordering, note identity, MIDI and transport](events-transport.md). No implicit dialect conversion, per-note parameter modulation or intra-block transport updates. |
| [Resources](runtime-services.md) | Direct callers can adopt compatible transient resources and, with exclusive access, a prepared resource and its persisted state together. `shared-preparation` adds a bounded transient publisher, not shared persisted adoption. The caller owns worker shutdown and off-audio reclamation. CLAP uses reactivation for resource changes. |
| [CLAP export](authoring-api.md#build-and-package-a-clap-plug-in) | `ClapExport`, descriptor and port mappings, `SingleComponentEntry`, `clack_export_entry!`, `F32Only` or `F32AndF64`, and the optional [product controller](authoring-api.md#clap-product-controller). The host supplies plain steps, not the runtime's full trajectory language. |

Test the default runtime without third-party dependencies and the opt-in `shared-preparation` feature separately. The latter is not required for CLAP. Examples, benchmarks, qualification tools, private implementation choices and Rust binary layout are not SDK interfaces.

### Updating from `bda43eb` to `96c9ee5`

- Use `runtime.schema()` for audio and event port lists and key lookups. To retain metadata independently of the definition, acquire and release `BoundComponent::shared_schema()` off the audio thread.
- Match `ChannelBuffer` variants directly instead of calling `relationship()`. Replace `events.for_parameter(index)` with `events.iter().filter(move |event| event.parameter() == index)`.
- Borrow choice text with `ChoiceId::as_str()`. Where an owned string is necessary, use `choice.as_str().to_owned()` in place of `into_string()`; the removed conversion also copied the text.

### Bounds and failure

- Size `ProcessConfig` for the accepted frame, event and byte budgets. CLAP authors set the `ClapExport` inspection and per-family limits. The default total input inspection cap is 1,024 records, not 1,024 admitted events of each kind. Parameter, note, MIDI and SysEx capacities default to zero. An oversized input batch fails process; flush ignores the whole batch because it cannot return an error.
- Output attempts consume capacity even when refused. Handle rejection explicitly; propagate essential failures. A preflight rejection does not end the activation. After DSP failure, discard partial output and deactivate before activating again. Do not retry on damaged history.
- The framework's bounded callback paths do not make arbitrary DSP, mapping code, sinks or workers realtime-safe. No deadline, gapless restart, device latency or track-count guarantee follows from allocation checks.

## Compiler, targets and hosts

Use Rust **1.98.0**, Edition 2024, as the reproducible qualification compiler. Development follows stable. This proposes a tested compiler, not a minimum Rust version or a promise about every later compiler. Record the compiler and native tools with each candidate.

The runtime and CLAP gates run without a DAW. A named-host result applies only to the tested version, platform and scenarios. Run that integration check when making or refreshing the corresponding support claim, not for routine core changes.

| Native target | Headless baseline checks | Separate host integration coverage |
| --- | --- | --- |
| `aarch64-apple-darwin` | Rust consumer and CLAP package | REAPER 7.86 at `bda43eb`: scan, automation, active save/reopen, latency compensation and both restart paths in the [documented scenarios](validation.md#reaper-786-smoke--2026-11-30). Not refreshed for this baseline. |
| `x86_64-unknown-linux-gnu` | Rust consumer and CLAP package | None proposed. |
| `x86_64-pc-windows-msvc` | Rust consumer and CLAP package | None proposed. No native worker-unload claim. |

A target identifies a native build and test environment, not a minimum OS version or support for every machine running that OS. The [VST3 and macOS output probes](validation.md#cross-format-differential-gate) test portability of the core. They do not add supported backends.

## Three independent compatibility decisions

1. **Rust source.** `90dd4b6` defines the first reviewed source boundary, with the unchanged `ddda1d7` consumer and external examples building against it. For each proposed compatible update, retain those sources, review public API differences and rebuild the consumers. Adding a variant to an exhaustive error enum or a required trait item can break callers even when the [upgrade rehearsal](validation.md#sdk-upgrade-rehearsal) passes. No semver or MSRV commitment follows.
2. **Saved state.** `90dd4b6` passes the reviewed current-format and historical-fixture tests, including restoring the `ddda1d7` preset across the Git pin. Review [CHSS v1 readers, writers and limits](state-format.md#candidate-reader-and-writer-policy) independently for each update. CLAP uses the default 1 MiB complete envelope budget. Direct callers choosing larger limits cannot assume CLAP interchange. Retain canonical bytes and expected renders; test older bytes through both paths, including rejection without live mutation. The component owns semantic IDs, supported schema versions and migrations. No commitment covers arbitrary pre-alpha bytes.
3. **Host sessions.** No host-session baseline is approved at `90dd4b6`. Prior REAPER 7.86 evidence belongs to `bda43eb`. For a later named-host claim, preserve export identity, backend port and parameter IDs and host-visible meanings, then reopen a saved session and replay automation in that host. A passing CHSS restore cannot detect a reassigned CLAP parameter ID.

Approve each scope explicitly or narrow it to the evidence. Meeting the gates below does not itself authorize a version, publication or release.

## Core stability gates

Use these criteria when evaluating a stability claim for the component runtime and CLAP export. They do not freeze pre-alpha interfaces or determine the [implementation sequence](../roadmap.md).

1. **Consistent semantics.** Resolve known admission/state/resource contradictions. Successful framework-generated state must reload under the same schema and component policy. Define how admitted automation, coupled state, desired controls, and applied resources preserve that property; do not repair invalid state silently at save time.
2. **Portable processing contracts.** Specify trajectory domains and boundary anchors, supported event targeting, layout semantics, offline behavior, and failure transitions. Qualify typed gestures/control origins, observation and echo suppression without a window-system dependency. Use primary format contracts and bounded source-level probes to challenge CLAP-centric assumptions without requiring another production adapter.
3. **Closed resource lifecycles.** Qualify preparation, publication, adoption, supersession, cancellation, deactivation and unload. No last-owner destruction or waiting on the callback; no background result may revive retired instance state. Preparation required for repeatable offline output must not depend on wall-clock races.
4. **Usable, bounded authoring.** Exercise linked-channel/sidechain DSP, typed controls, direct embedding, and a resource-backed processor. Measure realistic parameter/event/channel workloads; document supported budgets and overload behavior rather than equating bounded work with negligible cost. Add helpers only where they remove demonstrated repeated work.
5. **Matching evidence.** Tie each result to its revision and scope. Runtime readiness requires the Rust, dependency, lifecycle, realtime and performance checks. CLAP readiness also requires adapter and package conformance. Only a named-host support claim requires automation, save/reopen, restart and delay compensation in that host. If a host exposes a runtime or adapter defect, reproduce it headlessly where possible and block the affected layer until fixed.
6. **Explicit compatibility decision.** Review the supported API/feature/platform matrix, error and resource limits, state/identity policy, versioned compatibility fixtures, compiler policy, and known exclusions. State the API and wire-format commitments separately. Stability, version milestones, publication, and commercial terms still require explicit decisions.
