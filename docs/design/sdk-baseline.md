# Candidate SDK baseline

**Pre-alpha.** This is the proposed support boundary for the first qualified core (M4). Today, pin an exact Git commit and keep the consumer lockfile. No revision has been approved as a compatibility baseline. See [qualification evidence](validation.md#pre-release-qualification-scope) for what has actually run and [the execution plan](../next-runtime-slice.md#5-qualify-and-review-the-declared-core) for remaining work.

## Two consumer workflows

| Consumer | Candidate contract | Outside the contract |
| --- | --- | --- |
| Rust application or library | Depend on `chassis-runtime` alone. Bind a component, activate it, process caller-owned buffers and timed events, save and reopen state. Run sequentially offline or inside a caller-owned realtime loop. | Device and file I/O, graph scheduling, a worker pool, random-access rendering and application documents. |
| CLAP author | Put the same DSP library behind a `chassis-clap` export at the **same commit**. Build a native, single-component package with explicit deployment IDs. Exchange complete component state with the direct runtime. | A plug-in host, editor toolkit, signing, installers, other formats or a guarantee that arbitrary hosts behave alike. |

Start with [embedded gain](../../crates/chassis-runtime/examples/embedded_gain.rs) or [build the shared effect outside the workspace](authoring-api.md#build-and-package-a-clap-plug-in). The candidate distribution route is Cargo Git dependencies, including the [reviewed Clack sources](../research/clack-pinned-adapter-audit.md). Neither a registry release nor downstream Cargo patches are required. [Licensing](../licensing.md) is a separate constraint on distribution.

## Rust source boundary

Review the public Rust API of both crates, including re-exports, trait obligations, error enums and feature-dependent items. The proposed default is to cover all public items, not just those used by the examples. Before approval, remove or explicitly isolate any public implementation detail that cannot carry that commitment. In particular, review the Clack-facing `ChassisPlugin`, `ChassisShared`, `ChassisMainThread` and `ChassisAudioProcessor` types separately from the supported export recipe. Public visibility alone does not establish a supported way to drive the adapter directly.

| Area | What a consumer should be able to rely on |
| --- | --- |
| [Definition and execution](runtime.md) | `Component`, `BoundComponent`, `InstanceRuntime`, `Processor` and `Process<S>` share one lifecycle across effects, instruments and event-only components. Activation fixes whole I/O, frame bounds and latency. Tail and restart requests are separate from latency. |
| [Audio](process-buffers.md) | `f32` and `f64` where implemented; mono, stereo and discrete layouts; exact in-place, disjoint, input-only and output-only views. Stereo rendering and paired sample transforms use the same block rules. No inferred speaker labels or partial writable overlap. |
| [Controls and events](parameters-state.md) | Typed parameters, plain and normalized trajectories with explicit source anchors, opted-in global float modulation, gestures and observations. Preserve [source ordering, note identity, MIDI and transport](events-transport.md). No implicit dialect conversion, per-note parameter modulation or intra-block transport updates. |
| [Resources](runtime-services.md) | Direct callers can adopt compatible transient resources and, with exclusive access, a prepared resource and its persisted state together. `shared-preparation` adds a bounded transient publisher, not shared persisted adoption. The caller owns worker shutdown and off-audio reclamation. CLAP uses reactivation for resource changes. |
| [CLAP export](authoring-api.md#build-and-package-a-clap-plug-in) | `ClapExport`, descriptor and port mappings, `SingleComponentEntry`, `clack_export_entry!`, `F32Only` or `F32AndF64`, and the optional [product controller](authoring-api.md#clap-product-controller). The host supplies plain steps, not the runtime's full trajectory language. |

Test the default runtime without third-party dependencies and the opt-in `shared-preparation` feature separately. The latter is not required for CLAP. Examples, benchmarks, qualification tools, private implementation choices and Rust binary layout are not SDK interfaces.

### Bounds and failure

- Size `ProcessConfig` for the accepted frame, event and byte budgets. CLAP authors set the `ClapExport` inspection and per-family limits. The default total input inspection cap is 1,024 records, not 1,024 admitted events of each kind. Parameter, note, MIDI and SysEx capacities default to zero. An oversized input batch fails process; flush ignores the whole batch because it cannot return an error.
- Output attempts consume capacity even when refused. Handle rejection explicitly; propagate essential failures. A preflight rejection does not end the activation. After DSP failure, discard partial output and deactivate before activating again. Do not retry on damaged history.
- The framework's bounded callback paths do not make arbitrary DSP, mapping code, sinks or workers realtime-safe. No deadline, gapless restart, device latency or track-count guarantee follows from allocation checks.

## Compiler, targets and hosts

Use Rust **1.98.0**, Edition 2024, as the reproducible qualification compiler. Development follows stable. This proposes a tested compiler, not a minimum Rust version or a promise about every later compiler. Record the compiler and native tools with each candidate.

| Native target | Candidate checks | Production host scope to qualify |
| --- | --- | --- |
| `aarch64-apple-darwin` | Rust consumer and CLAP package | REAPER 7.86 only: scan, automation, active save/reopen, latency compensation and both restart paths in the [documented scenarios](validation.md#reaper-786-smoke--2026-11-30). |
| `x86_64-unknown-linux-gnu` | Rust consumer and CLAP package | None proposed. |
| `x86_64-pc-windows-msvc` | Rust consumer and CLAP package | None proposed. No native worker-unload claim. |

A target identifies a native build and test environment, not a minimum OS version or support for every machine running that OS. The [VST3 and macOS output probes](validation.md#cross-format-differential-gate) test portability of the core. They do not add supported backends.

## Three independent compatibility decisions

1. **Rust source.** Once a baseline is approved, retain its unchanged consumer sources and dependency resolution evidence. For each proposed compatible update, review public API differences and rebuild the consumers against the candidate. Adding a variant to an exhaustive error enum or a required trait item can break callers even when the [upgrade rehearsal](validation.md#sdk-upgrade-rehearsal) passes.
2. **Saved state.** Review [CHSS v1 readers, writers and limits](state-format.md#candidate-reader-and-writer-policy) independently. CLAP uses the default 1 MiB complete envelope budget. Direct callers choosing larger limits cannot assume CLAP interchange. Retain canonical bytes and expected renders; test older bytes through both paths, including rejection without live mutation. The component owns semantic IDs, supported schema versions and migrations. No commitment covers arbitrary pre-alpha bytes.
3. **Host sessions.** Preserve the export identity, backend port and parameter IDs and host-visible parameter meanings for compatible product updates. Test reopening a session and replaying automation in the named host. A passing CHSS restore cannot detect a reassigned CLAP parameter ID.

Approve each scope explicitly or narrow it to the evidence. Meeting the [core gates](../roadmap.md#core-stability-gates) does not itself authorize a version, publication or release.
