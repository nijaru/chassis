# Validation and Conformance Strategy

## Goal

Framework correctness must be observable and reproducible. Keep separate evidence for:

- Rust/type correctness;
- format/API conformance;
- realtime allocation/work guarantees;
- lifecycle/ownership correctness;
- state/identity compatibility;
- cross-format semantic parity;
- performance;
- production host qualification.

A stronger claim requires matching evidence. One build, validator pass, or successful DAW load does not imply the others.

## Pre-release qualification scope

The [SDK baseline](sdk-baseline.md) remains a proposal. Check the runtime and CLAP export without a DAW. A host run qualifies only the named integration. It cannot replace the headless checks.

### M4 candidate — `bda43eb`

Local checks used Rust 1.98.0 on Apple M3 Max, macOS 26.7.3 arm64 (25G342), except Miri.

- **Hosted checks.** [Rust CI](https://github.com/nijaru/chassis/actions/runs/49251929308) passed the Linux jobs, including exhaustive Loom and native unload, and Windows portable tests. The macOS portable job was queued at review. [CLAP Conformance](https://github.com/nijaru/chassis/actions/runs/49251929216) passed on macOS arm64, Linux x86-64 GNU and Windows x86-64 MSVC, including four packaged fixtures, the external consumer and five-second two-worker fuzz runs per fixture. The validator flagged denormal timing on the trim fixture on macOS (2.02×) and Windows (2.28×), and on the external export on Linux (2.27×). These ratios include input generation and do not isolate DSP cost.
- **Runtime and adapter.** 401 default and 408 all-feature workspace tests passed, including the [consumer probes](#offline-edit-and-stateful-chain-at-7ec480b). The external runtime-only render, native prepared-resource shutdown, 13 VST3 probe tests and hardware-free device test passed. Strict-provenance Miri (nightly `a27f10be2`) passed the four raw audio tests under both Stacked and Tree Borrows, plus the trim preset and delay reset tests under Stacked Borrows. This targeted rerun does not repeat the entire earlier Miri matrix.
- **Performance.** Both `ddda1d7` and `bda43eb` passed all 228 [useful-DSP preflights](#realtime-allocation-and-performance). Two runs each, old/new/new/old, thin LTO on AC power. Median ratios of candidate to previous mean batch p50 were 1.023× bare DSP, 1.022× runtime and 1.024× CLAP. Median absolute repeat differences relative to the pair mean were 3.65% old and 1.99% new. At 128 frames, stereo plus stereo sidechain, shared evaluation and 64 events, candidate p50s spanned 1.89–2.00 µs direct and 2.65–2.84 µs CLAP across both precisions and runs. The similar shift in bare DSP gives no clear evidence of a framework regression. These are not callback deadlines. The matrix measures steps and modulation; trajectory correctness ran separately, not a new ramp timing comparison.
- **Source and state.** Relative to `ddda1d7`, the runtime added schema parameter lookup and clarified that tail includes delayed output. Authors relying on the default zero tail must check their delayed processors. No adapter or production codec changes. The [public Git lock replay](#sdk-upgrade-rehearsal) restored the previous consumer's preset and matched its lock except for the SDK source. The unchanged export passed 34 validator checks with nine skips, no failures and one denormal timing warning (2.60×). The four local native packages validated without warnings or failures. This is evidence for those consumers, not a general source or wire guarantee.
- **Host integration.** [REAPER 7.86](#reaper-786-candidate-refresh) passed separately. No previous-build session was replayed.

### Headless candidate — `ddda1d7`

[Earlier Rust CI](https://github.com/nijaru/chassis/actions/runs/48905232607) and [CLAP Conformance](https://github.com/nijaru/chassis/actions/runs/48905232614) passed for this revision.

- **Rust and lifecycle.** On macOS 26.7.3 arm64 (M3 Max, Apple clang 21, Rust 1.98.0), 394 default and 401 all-feature workspace tests passed, including callback heap checks, overload rejection, panic containment and resource reclamation. The one ignored exhaustive Loom model passed in its dedicated Linux job. The dependency gates passed with unused license allowances and a warning for yanked `pin-project-lite` 0.2.17 in Loom's dev graph.
- **Unsafe boundaries.** Strict-provenance Miri exposed a [test-host pointer lifetime error](../research/clack-pinned-adapter-audit.md#multi-port-test-host) at `f42feb8`. The candidate separates main and sidechain tables without changing shipping code. Nightly `4d56d8a174` passed 48 focused Stacked Borrows cases covering audio, MIDI, notes, publication, controller callbacks, state, descriptors, tail and failure paths. The four raw audio cases also passed Tree Borrows. These checks do not establish safety for invalid host pointers.
- **State.** The [partitioned render](../../crates/chassis-clap/tests/exported_bypass.rs) loaded direct-runtime bytes through CLAP, compared audio and final bytes, then reopened the CLAP save in the runtime. The separate `--github --baseline 9343dc2` upgrade passed 35 validator tests without warnings on macOS. The [ASan decoder campaigns](../../tools/chss-fuzz/README.md) ran for 181 seconds each with the same nightly and cargo-fuzz 0.13.2: 25,582,378 raw inputs (seed 3482574570) and 323,822 near-limit recipes (seed 3482363952), no crashes or assertion failures.
- **Packages.** All three targets validated four native packages and the independent Git consumer without failures. Each native package passed two-worker, five-second fuzzing. The sole hosted warning was Linux delay processing (2.23×). That ratio includes input generation; [isolated measurements](#callback-costs-at-7a9474e) found no comparable callback slowdown on the tested i9. They cannot isolate the hosted runner's cause. The local Mac rerun had no warnings.

### Candidate compatibility review

**Rust source.** On macOS arm64 with Rust 1.98.0, both default and all-feature builds at `ddda1d7` passed warning-denied rustdoc and the four visibility lints below. The documented traits match the [implementor inventory](sdk-baseline.md#rust-source-boundary). The runtime has four non-exhaustive diagnostic enums and three other non-exhaustive enums: `ChannelLayout`, `AudioIoPolicy` and `EventDialect`. A separate Cargo root pinned to that commit exhaustively matched `InstanceProcessError`, `PreparationError` and `ClapControlError` in both configurations. Enabling `shared-preparation` added `rtrb` to the otherwise dependency-free runtime and exposed `PreparedPublisher`, `PreparedReturn` and `attach_prepared_publisher`. The consumer matched both return paths. This checks the proposed boundary, not source compatibility with arbitrary earlier snapshots.

**Saved state.** The [128-byte preset](../../examples/clap-conformance/dsp/qualification/trim-v1.chss) came from `cargo +1.98.0 run --locked --release -p chassis-conformance-dsp --example embed -- --save PATH` at `ddda1d7`. Keep these bytes independent of the current encoder. The [regression](../../crates/chassis-clap/tests/exported_bypass.rs) added at `aac7ac3` checks byte-identical direct and CLAP round trips, gain 0.25 without new events, then a CLAP step to 0.75 at frame four. This complements the [migration and rejection fixture](#historical-chss-restore-and-bounded-fuzz--2026-11-30); neither establishes a released schema.

The [independent v1 wire test](../../crates/chassis-runtime/tests/state_golden.rs) passed against both `ddda1d7` and `9bed113` on Linux x86-64 with Rust 1.98.0. It checks the seven value tags, their payloads and the proposed default limits. In a disposable `ddda1d7` build, swapping the signed and unsigned tags in both reader and writer still passed the all-values round trip but failed the independent byte check.

**Host identity.** The actual trim and delay entries now check [stereo port IDs, main/sidechain roles and reciprocal in-place pairs](../../crates/chassis-clap/tests/support/effect_ports.rs). Parameter checks cover Mode 7001, Trim 7002, Bypass 7003 and Long Delay 0, including plain ranges, defaults and flags. On Linux x86-64, Rust 1.98.0 passed 395 default workspace tests, the separately selected exhaustive Loom model and both affected test binaries with all features. On macOS arm64, strict-provenance Miri passed the preset and delay reset cases. The full local Mac run was stopped under load, not counted as a pass.

The headless review did not run a DAW. The [candidate smoke](#reaper-786-candidate-refresh) reopened projects with the same build; it did not retain a project for replay against a newer plug-in.

### Public Rust surface — `eda5478`

On macOS arm64, default and all-feature rustdoc showed both precision-specific entry implementations without private plugin or thread types in their bounds. Rust 1.98.0 accepted both crates with `unreachable_pub`, `unnameable_types`, `private_bounds` and `private_interfaces` denied. A separate Cargo root used only `chassis-clap` and `chassis-conformance-dsp` from the local Git pin to build the [controller example](authoring-api.md#clap-product-controller) with `Infallible`. The [actual-entry test](../../crates/chassis-clap/tests/host_product_controls.rs) separately rejects a fallible controller's setup without requesting a callback or flush.

The unchanged `44dde42` consumer restored its saved state and passed 35 validator tests against `eda5478`. It does not implement a controller or exhaustively match the four [extensible diagnostics](sdk-baseline.md#rust-source-boundary). Those callers need source changes: define `ClapController::InitError` and add fallback match arms respectively. There is no CHSS change.

All four native packages passed pinned validation and five-second fuzzing. The delay probe and separate controller export had denormal timing warnings (2.21× and 2.01× respectively) during concurrent checks. These are not controlled performance measurements. No DAW was rerun.

### Bound definitions — 2026-11-30

A separate Cargo root at `68eb3e8` reproduced a load accepted by one definition and later rejected by the original at activation. The two schemas were equal. At `c4db99a`, the runtime rejects a different binding for typed or byte loads, activation, and persisted-resource preparation. A failed request leaves an outstanding valid packet adoptable. The CLAP actual-entry test uses an `Rc`-owning definition and counts one construction and one schema capture through init, load, and reactivation. Replacing the runtime identity check with schema equality or restoring a second CLAP definition makes the corresponding regression fail.

The same code passed 397 all-feature workspace tests, formatting, strict Clippy, warning-denied API docs, dependency checks, and the macOS native unload probe. Default Stacked Borrows Miri (nightly `6c709eb42`) passed the actual-entry definition test and both descriptor tests. Separate pinned Cargo roots rendered/reopened the runtime-only gain and packaged the CLAP effect with audited Clack. On macOS arm64, all four native packages and the external package passed the pinned validator without failures or warnings; all four native packages passed their five-second, two-worker fuzz runs. REAPER 7.86 returned eight bit-exact renders, including active save/reopen and PDC at both rates. That refresh does not rerun the separate live restart experiments.

The useful-DSP benchmark passed all 228 preflights at `909ecf9` and `c4db99a`. Same Mac15,9 on AC, macOS 26.7.3 (25G342), Rust 1.98.0/LLVM 22.1.8, thin LTO and 16 codegen units; no concurrent builds or REAPER during timing. The two builds ran old/new/new/old. Median matched p50 ratios were **0.977× bare DSP, 0.980× direct runtime, and 0.985× CLAP**. Repeat differences (median/p95) were 4.81%/13.41% and 2.64%/15.34%, respectively. The result does not establish a speedup or qualify callback tails.

### State admission at the component boundary — 2026-11-30

At `7bd6f9b`, the actual-entry CLAP test observes one definition, one schema capture, one default construction and two validations (initial defaults and an explicit load), across two activations. A direct runtime test seeds an inactive instance from an admitted custom payload without importing its saved scalar values; a separate same-schema binding cannot use that payload. Historical migration, wire-budget rejection, canonical recall, prepared-state swaps, and allocation/reclamation checks pass without changing the CHSS envelope or the Clack pin.

On macOS arm64 with Rust 1.98.0: 398 all-feature workspace tests, strict Clippy and API docs, dependency checks, the native prepared-resource shutdown probe, and native validation and five-second fuzzing of all four CLAP fixtures passed. Separate Cargo roots built that exact revision: the runtime-only example rendered and restored state, and the external CLAP bundle passed 35 validator tests with zero failures or warnings. All 228 useful-DSP equivalence preflights passed against `fc90fa7`. The timing repeats varied more than the between-revision medians (p95 repeat differences above 100%); this run does not establish a throughput change. Final checks were headless; it does not refresh the REAPER evidence.

### Reusing a DSP library across deployments — 2026-11-30

At `8437d0c`, the conformance DSP lives in a runtime-only crate. The separately compiled CLAP export supplies a local `ClapExport` and constructs the foreign component without implementing or forwarding `Component`. Independent Cargo roots resolved the exact Git pin: the direct client had no CLAP or other runtime dependencies, rendered timed trim, and restored it in a fresh instance; the CLAP client packaged with the reviewed Clack source and passed 35 validator tests with no failures or warnings. The actual-entry test passes canonical state from direct embedding to CLAP, changes trim at frame 4, and restores the host's saved bytes in a fresh direct runtime. Both renders check the gain sample by sample.

On macOS arm64, the 396 default-run all-feature workspace tests, strict Clippy and API docs, dependency checks, and all four release packages' pinned validator and five-second fuzz passes succeeded. The focused REAPER 7.86 active-save case reopened with canonical CHSS and a bit-exact 48,000-frame render; the other render and live-restart cases were not repeated. This is same-revision interoperability, not an upgrade guarantee.

## Automated headless gates

### Rust CI

Linux:

- `cargo fmt --all -- --check`;
- `cargo test --workspace --all-features --locked` (one functional pass, including shared preparation);
- `python3 .github/scripts/check-external-runtime.py` (copy the public gain example from the exact commit, resolve only the pinned runtime from a separate Cargo root, and render and reopen state in release mode);
- `bash .github/scripts/check-prepared-unload.sh` (native C host and release fixture);
- isolated Rust VST3 and device partition tests, plus the [C++ restore case](#vst3-native-host-restore-probe);
- `cargo clippy --workspace --all-features --all-targets --locked -- -D warnings`;
- warning-denied `cargo doc --locked --no-deps --all-features -p chassis-runtime -p chassis-clap`;
- Loom publication and control-delivery models; the exhaustive root-snapshot model runs only in the dedicated Linux job (`cargo test -p chassis-clap --locked --test publication_loom -- --ignored` locally);
- `cargo deny check`;
- `cargo machete`.

macOS and Windows:

- `cargo test --workspace --locked` plus the shared preparation and live-latency composition fixtures with `shared-preparation` enabled;
- `cargo check --workspace --all-features --all-targets --locked`;
- isolated Rust VST3 tests on both platforms;
- native unload probe and [device probe](#standalone-macos-output-probe) link check on macOS only; Windows does not run a loader test.

Dependency-policy tooling is pinned in CI to `cargo-deny` 0.20.2 and `cargo-machete` 0.9.2.

### CLAP Conformance

On Linux, macOS, and Windows:

1. build the release conformance, delayed-probe, note-probe, and MIDI-probe artifacts;
2. package the platform-native `.clap` forms;
3. build `clap-validator` from pinned revision `b2f1d9b79b1d264a5747f46707d72b1aa40a02ef`;
4. run the validator on all four artifacts;
5. render and reopen the conformance DSP in a runtime-only Cargo root; then build its CLAP export from a separate Cargo root, verify the audited Clack resolution, and package and validate that external artifact;
6. run a bounded five-second two-worker fuzz pass on each in-workspace artifact.

At `ddda1d7`, local macOS validation passed 35 conformance, 33 delay, 37 note and 34 MIDI tests out of 44 per package. The rest were skipped. Windows skips one additional Unix-only check per package. The [native packager](../../tools/package-clap.py) is shared. Actual-entry tests supplement the validator's generated events with SysEx and MIDI 2/UMP cases.

These gates do not establish production DAW behavior or representative performance.

### SDK upgrade rehearsal

For a candidate, rerun the external consumer check with an earlier Git commit that includes the conformance `embed --save/--restore` example (first available at `7c48cd7`). With `--github`, both SDK revisions must already be available from the public Git URL in the README; omit it to test unpublished commits from the local clone.

```sh
RUSTUP_TOOLCHAIN=1.98.0 python3 .github/scripts/check-external-clap.py \
  --github --baseline <earlier-commit> --validator target/clap-validator/bin/clap-validator
```

The baseline's runtime writes state after a timed edit. HEAD must compile the baseline's unchanged consumer sources, restore those bytes in a fresh instance, and render the recalled gain exactly. The unchanged CLAP export must also package and validate against HEAD. This checks the direct-runtime restore across pins and the CLAP authoring API; it does not check an old DAW session or substitute for the separate historical component migration test. The baseline is chosen for each review, not fixed as a supported pre-alpha version. The same-revision CI check still runs without `--baseline`.

For a stricter comparison, replay the [external consumer lockfile](../../.github/fixtures/external-clap/ddda1d7/Cargo.lock) with Python 3.11+ and both commits in the local Git history:

```sh
RUSTUP_TOOLCHAIN=1.98.0 python3 .github/scripts/check-external-clap.py \
  --replay-lock .github/fixtures/external-clap/ddda1d7/Cargo.lock \
  --validator target/clap-validator/bin/clap-validator
```

The lock identifies the consumer commit. Cargo starts from a copy and resolves the new SDK pin. Before the locked build, the script compares the parsed lockfiles, ignoring only the source shared by Chassis and vendored Clack. Review any diff separately; `--baseline` alone permits fresh resolution. To retain another consumer, run the same-revision check at its published Git commit with `--github --save-lock NEW_PATH`. This writes a new file only after success. The runtime-only example needs no registry lock: it checks that its only dependency is the pinned runtime.

Rust 1.98.0 produced identical `ddda1d7` consumer locks on macOS arm64 and Linux x86-64. On Linux, both local and public Git replays against `ec11c07` restored the saved gain and matched the lock. Each validator run had 34 passes, nine skips, no failures and one denormal timing warning. Adding a direct `clap-sys` dependency in a disposable consumer failed the comparison even though the crate was already present transitively. These revisions share production code; this tests the rehearsal, not compatibility across an implementation change.

The first rehearsal restored `7c48cd7` output at `7fd9e96` from a clean Cargo home using the public Git URL. On macOS arm64, the unchanged export passed 35 validator tests with zero failures or warnings. Both pins have the same production runtime and adapter; this qualifies the distribution route and rehearsal, not a changed SDK. A disposable candidate that changed the CHSS envelope version and removed v1 admission failed with `UnsupportedEnvelopeVersion(1)`. The example's bounded file reader also rejects a 1 MiB + 1 byte file without reading beyond that limit. Separately, locked all-feature/all-target workspace checks passed on macOS arm64 with Rust 1.95.0 and 1.99.0. The CI baseline remains 1.98.0; those builds are not MSRV or platform support claims.

On macOS arm64 with Rust 1.98.0, the local Git rehearsal from `9343dc2` to `a039d99` restored the previous consumer's CHSS and rendered the expected gain. Both the unchanged export and the new sample-mapping export passed 35 validator tests with no failures or warnings. This exercises a changed runtime but not exhaustive matches on the new error variants, a wire-format change or a DAW session upgrade.

At `a039d99`, all four local CLAP packages passed validation and five-second fuzz runs. The shared trim DSP also passed the 13 Rust VST3 cases, the C++ restore probe and both silent macOS device runs. The device renders matched the sample and state oracles without Rust heap activity during processing. No production DAW was rerun.

Hosted workflows and local results are separate evidence. Before publication, hosted jobs were rejected and local checks supplied the interim record. Consult the actual workflow run for the revision under review before claiming Linux/macOS/Windows coverage. The dated validator, host, and benchmark results below are baselines, not automatic qualification of later commits.

### Prepared-resource shutdown and M3 exit — 2026-11-30

Run `bash .github/scripts/check-prepared-unload.sh` with a native C compiler and Rust toolchain (CI uses Rust 1.98.0). The [probe](../../crates/chassis-runtime/examples/prepared-unload/probe.rs) is a release `cdylib` using the public shared-preparation API. A [native C host](../../crates/chassis-runtime/examples/prepared-unload/host.c) loads it and runs control work on a host-owned thread. A separate audio thread adopts a replacement in a real stereo block and exits. Control leaves the displaced object unread in the return lane, destroys the activation while a worker is blocked, then lets the worker finish. The closed publisher returns the late object. Drop witnesses require destruction of the active, late, and unread objects on the control thread, in that order. The host joins that thread before closing the loader reference. A failed probe exits without releasing the fixture. A disposable mutation that leaked the late object failed this fence before loader release.

Linux (arm64, Debian Bookworm with Rust 1.100.1 locally) performed two actual load/shutdown/unload cycles in one process. Each cycle checks that `RTLD_NOLOAD` first sees and then no longer sees the image; the second load checks that module state starts fresh. On macOS 26.7.3 arm64 with Rust 1.98.0, the default build passed the worker/result fence but dyld retained the image after `dlclose`. The binary contains Mach-O thread-local descriptors from statically linked Rust `std`, consistent with [dyld's unload policy](https://github.com/apple-oss-distributions/dyld/blob/fd8d0c4d52320ebf64db34f3cb280310d905c5ae/common/MachOAnalyzer.cpp#L2829-L2847). A second macOS build linked the same toolchain's `std` dylib separately and passed both actual unload cycles. That linkage is for qualification only; the default macOS artifact is not claimed to unmap.

Together with the direct and shared table fixtures below, this establishes **M3's bounded direct-embedding exit**: compatible replacement, state/controls pairing, supersession, off-audio reclamation, and a late-worker shutdown pattern. It does not qualify concurrent persisted publication, native Windows unload, or a production/CLAP module with background workers. CLAP still uses reactivation for resource changes; real DAW and representative cost evidence belong to M4.

### Live persisted replacement in direct embedding — 2026-11-29

The [persisted table fixture](../../crates/chassis-runtime/tests/support/persisted_table.rs) submits a worker-prepared table with its complete state through the public process entry. A table with the correct shape but wrong contents is refused. While pending, save and ordinary DSP see the old generation. A normalized ramp that would have used the old coordinate instead fails against the candidate's plain baseline. The retry uses the new table and base values, retains current held modulation, completes the normalized endpoint, and makes only the matching generation saveable. Existing gestures retain End but lose Change; a new gesture can change normally.

The fixture checks stale ownership after reset, cancellation, an accepted identical or restart-requiring load, supersession, and reactivation. A returned DSP failure after adoption keeps the new complete load but commits no base or modulation endpoint. Heap probes cover the process and reset paths, including rejection and adoption; displaced ownership returns in the borrowed packet for off-callback reclamation. All three cases and the existing gesture and semantic-state suites passed strict-provenance Miri on macOS arm64. These checks do not qualify shared persisted publication, a module unload, or a live CLAP resource change.

### Shared prepared-resource handoff — 2026-11-29

The `shared-preparation` [table fixture](../../crates/chassis-runtime/tests/support/live_table/shared.rs) moves the active runtime to a native audio thread, stages a caller-owned worker's result from control, and sends displaced or unadopted boxes back. Invalid blocks leave the submission pending. A delayed return consumer holds the only submission credit even after adoption. A separate race test polls both directions without test channels ordering the exchange. Reset and accepted state load invalidate work, while a custom-state change closes the publisher until reactivation. Both shutdown orders cover unread or unprocessed ownership; a focused test also pauses product validation during shutdown. The process/reset heap probes count allocation and deallocation, and drop counters verify off-callback destruction.

The default workspace passed 387 tests and the all-features workspace passed 392 on Rust 1.100.1. The feature-enabled runtime suite passed on Rust 1.98.0. The nine direct/shared table cases and the validation/shutdown race passed strict-provenance Miri on macOS arm64. This qualifies transient ownership transfer in direct embedding, not persisted live replacement, production module unload, or CLAP resource adoption.

For a local cost comparison, a disposable Rust 1.98.0 release probe reused two table allocations and called the same two-frame stereo fixture with no events (Mac15,9, macOS 26.7.3). Medians of 17 groups of 40,000 callbacks, including fixture setup and heap-probe instrumentation per block: **92.3 ns** exclusive idle / **93.8 ns** shared idle; **94.5 ns** exclusive adoption / **96.3 ns** shared adoption. Submission and reclamation were outside the timer and on the same thread. This isolates the added polling/swap path with hot caches; it does not measure cross-core publication latency, DAW behavior, or representative callback tails.

### Exclusive prepared-resource adoption — 2026-11-29

The [direct table fixture](../../crates/chassis-runtime/tests/support/live_table.rs) (`cargo test -p chassis-runtime --test realtime_alloc live_table`) exercises a transient two-value table with a real typed selector trajectory. An invalid block does not adopt, the next valid block uses the replacement on both channels, and a full retired slot defers adoption until the caller drains it. The per-thread heap probe covers both allocation and reclamation on adoption, deferral, reset, and returned DSP failure. Drop counts place destruction on the exclusive control owner. DSP failure after adoption does not commit control endpoints.

The fixture returns rejected and superseded ownership, distinguishes failed load from accepted identical load, and preserves the custom-state reactivation gate. A caller-owned worker is deliberately released after load/reset/reactivation or instance destruction. Its old ticket cannot target a new request; offline rendering joins preparation before using the selected result. The five cases passed natively and with strict-provenance Miri on macOS. All 387 workspace tests passed on Rust 1.100.1 and 1.98.0. The four native CLAP exports passed the pinned validator without warnings or failures, plus separate five-second, two-worker fuzz runs. This proof covers an exclusive runtime, one staged and one retired object, not concurrent handoff, persisted live replacement, CLAP worker unload, or M3 exit.

### CLAP control delivery after dynamic loading — 2026-11-29

The per-instance native offer marker replaces the original Rust TLS guard. To isolate loader effects, a native macOS arm64 C host started two pthreads **before** `dlopen` of a release conformance dylib built with Rust 1.98.0 and a disposable controller. The host activated at 48 kHz, queued one discrete trim edit, then ran a one-frame f32 callback with stereo main and sidechain, preallocated buffers and an accepting sink. It stopped the first worker, submitted a second edit, and ran the next callback on the second worker. The macOS system malloc logger counted allocation and free events during `process` only. Both callbacks returned Continue and delivered Begin/Value/End in order. The original `fedd286` TLS build made **one allocation on each worker's first offer**; the native-marker build made **zero allocations and zero frees** on both. This is system-heap evidence for that native host scenario, not a general DAW or cross-platform allocator guarantee.

The expanded actual-entry tests additionally distinguish active-stopped flush from timed process endpoint supersession, assert the activation-time normalized coordinate positively, exercise a real stale endpoint versus a concurrent normalized edit, and allow delivery during a paused state-stream read. Nested A → B → A still rejects the reentered load before stream I/O. The private registered-waiter test asserts handoff without depending on sleep-based timing. All 21 actual-entry controller cases and three private controller cases passed strict-provenance Miri on macOS. All four default macOS exports passed the pinned patched validator (zero failures/warnings) and separate five-second, two-worker fuzz runs. These default exports and the disposable controller probe establish separate claims.

### Bounded CLAP product controls and M2 exit — 2026-11-13

At code revision `4891932729ecd598cf18129ea3d40f69f30572b4` on macOS 26.7.2 arm64:

- 379 workspace tests, including doctests, passed on stable Rust 1.99.1 and CI-baseline Rust 1.98.0, without failed or ignored tests. Formatting and strict all-feature/all-target Clippy passed on both compilers; warning-denied rustdoc, local Markdown destinations and diff checks passed. Exact coordinate/audio assertions are retained with a reasoned float-comparison lint allowance for the older compiler. Local `cargo-deny` 0.19.0 passed with unused-license-allowance warnings; `cargo-machete` 0.9.1 found no unused dependencies. Package versions, dependencies, audited Clack source, compiler/validator pins and CHSS bytes are unchanged.
- The optional public `ClapController` / scoped `ClapControls` uses one instance-lifetime, value-free `GestureProtocol`, one canonical plain/coordinate projection and one bounded essential-notification FIFO. Default `NoController` provisions no driver, ledger or queue. [Authoring](authoring-api.md#clap-product-controller) selects the third entry generic; the [actual-entry fixture](../../crates/chassis-clap/tests/host_product_controls.rs) is runnable without a GUI or production test endpoint.
- Eighteen actual-entry cases protect admission-before-acceptance, future End credits, every refused history prefix, bounded stale inspection, parameter-specific supersession, non-echoing external ingress, exact non-injective coordinates, identical/rejected loads, stopped/active/custom-gated lifecycle, controller panic/disable/closure and timed MIDI ordering. Real f32/f64 audio and zero Rust heap allocation/deallocation are checked on the qualified consumer calls, including first output on fresh and migrated audio threads, refusal, stale removal and reserved End delivery. Expected non-realtime Busy-load logging is outside counted regions; deliberately blocking host race fixtures are correctness checks, not realtime qualification.
- Independent review identified two load/output hazards: ordinary concurrent valid loads must not fail merely because audio is offering output, and instance-pointer TLS can self-wait under A → B → A reentry. A registered non-realtime handoff now prevents fresh audio acquisition while a loader waits; nesting-safe scoped TLS rejects same-thread reentrant load before I/O. Main metadata is borrowed before waiting. Stream failure and component-validation panic release claims/borrows and preserve deferred service. Terminal publication faults request main service even with an empty queue and outstanding gesture debt. Follow-up review found no remaining actionable issue in these paths.
- Regression controls restore the old single-try load and post-DSP synchronization separately: the concurrent-load test fails with rejected preset loading, and the during-DSP normalized edit fails with `forward mapping ran after successful DSP/tail completion`. Both mutations were reverted. The corrected path retains consumed `.8` during the in-flight block and maps desired `.2` only at the next block start; completion invokes no author mapper.
- Ten [publication Loom cases](../../crates/chassis-clap/tests/publication_loom.rs) cover paired/per-parameter state and source precedence; four [delivery cases](../../crates/chassis-clap/tests/control_delivery_loom.rs) cover coherent slot reuse, refusal/order, load cutoff visibility and registered handoff. Delivery exploration has two actors and a two-preemption bound with finite attempts, not a fairness/liveness proof. Negative controls fail for weakened head publication, tail handoff, claim acquisition and early claim release. Tail sensitivity uses an explicitly documented Relaxed copy-completion witness; atomic payload assertions alone did not expose that missing ordering edge. The weakened publication ticket allocator also fails its model. All mutations were restored.
- Strict-provenance, default-Stacked-Borrows Miri `0.1.0 (9c5648833e 2026-11-10)` passed 56 focused cases: eighteen actual product-entry tests, twelve queue/claim/closure tests, twenty publication tests, four standalone gesture-authority tests, plus existing actual-entry reentry and concurrent active save. Native long heap probes, finite models and these Miri cases establish separate claims, not whole-Clack qualification or arbitrary host-pointer safety.

Hosted [Rust CI](https://github.com/nijaru/chassis/actions/runs/43369662328) passed all seven jobs at this exact source revision, including 379 tests on Linux, Windows and macOS. [CLAP Conformance](https://github.com/nijaru/chassis/actions/runs/43369662410) passed all three OS jobs; each release build, packaging, corrected pinned-validator source test, four validations and four separate five-second two-worker fuzz passes was inspected. The same four exports were independently built, packaged, validated and fuzzed locally on macOS with Rust 1.98.0. All sixteen validator runs had zero failures; Linux emitted denormal-cost warnings for conformance (5.39×) and delayed probe (2.14×), while hosted Windows/macOS and local macOS had zero warnings. All sixteen bounded fuzz passes succeeded. Windows retained its additional platform-inapplicable `scan-rtld-now` skip. These warnings are not representative performance or causal overhead evidence. Existing packaged exports use the default controller capability; enabled-controller ABI behavior is qualified by the in-process public-entry fixtures, not a new dynamically packaged controller product.

**M2's declared bounded usable exit is demonstrated at this revision**, retaining M1 behavior: application-origin main-thread edits and host automation use the same state authority, explicit gestures/origins and bounded essential delivery under its declared supersession policy. This is a pre-alpha usability checkpoint, not API/CHSS stability, a release, arbitrary-scale/scheduling proof, new timing guarantees or production-DAW qualification. Delivery depends on continued host service/acceptance; load progress depends on the current foreign callback returning. Cross-thread UI endpoints and DSP-originated parameter notifications are not provided. Compatible prepared-resource adoption/lifetime is the [next milestone](../roadmap.md#m3--resource-backed-dsp); refreshed real-host and compatibility evidence remains part of M4. This record qualifies the source revision above, not its later evidence-only documentation commit.

### Concurrent CLAP flush ingress — 2026-11-12

At code revision `a911ca13fc098b47691e7732ab231cd9a44ca791` on macOS 26.7.2 arm64:

- 328 workspace tests, including doctests, passed on stable Rust 1.99.1 and CI-baseline Rust 1.98.0, with no failures or ignored tests. Formatting, strict all-feature/all-target Clippy, warning-denied rustdoc, local Markdown destination and diff checks passed. Local `cargo-deny` 0.19.0 passed with unused-license-allowance warnings; `cargo-machete` 0.9.1 found no unused dependencies. Package versions, dependencies, audited Clack source, validator pin and CHSS bytes are unchanged.
- A regression first failed on the old shared-writer CAS: valid void-flush input could be discarded during complete-state publication. The [publication implementation](../../crates/chassis-clap/src/parameters/publication.rs) now composes complete replacements with versioned per-parameter latest ingress. Queries, save, activation and processing use one desired view. Tests cover a paused replacement writer, repeated sets, coherent save/synchronization without another audio callback, replacement cutoffs, unrelated control edits, combined cache tokens and stale DSP completion. Old single-writer rejection models were replaced, not retained as qualification of the new protocol.
- The eight [Loom cases](../../crates/chassis-clap/tests/publication_loom.rs) cover source serialization, scalar/custom-epoch coherence, concurrent flush/replacement/snapshot ordering, and both sides of the DSP ticket-reservation race. The three-thread case explores schedules bounded to two preemptions; the others use the default exhaustive model. A deliberately weakened Relaxed ticket allocator failed the concurrent-load model before being reverted. This is focused weak-memory evidence, not a proof of arbitrary scheduling or the whole adapter.
- Revision exhaustion preserves the final saveable state and disables further mutation/processing rather than wrapping. Independent review found an interruption-versus-exhaustion race that could otherwise admit partial payload into save. Its regression failed before sticky fault flags made interruption dominate exhaustion. Interrupted dirty publication now rejects save and continued processing. These terminal cases are production-unit qualification, not part of the Loom model.
- Actual inactive and active-stopped flush paths, including malformed recognized input, record **zero allocations/deallocations**; existing full f32/f64 callback heap checks remain passing. Reentrant main-thread queries from foreign input-list callbacks complete and observe already-published points. Strict-provenance, default-Stacked-Borrows Miri `0.1.0 (9c5648833e 2026-11-10)` passed thirteen publication cases, that actual-entry reentry test, and concurrent active save: fifteen focused tests. Miri exposed the pinned development host's known multiport pointer-table reborrow in the active-save fixture; it now owns stable raw tables without weakening the save assertions or changing shipped Clack source.
- Ingress storage is setup-allocated `O(P)` for `P` parameters. Publishing an already-normalized flush set performs fixed work, full snapshots/completion are `O(P)`, and callback snapshots have eight attempts. Source gates never span foreign callbacks. Non-realtime readers may retry without a fixed bound; no main-thread latency or new performance claim follows from these checks. Product-originated ordered notifications cannot use these coalescing registers as a substitute for essential delivery history.

Hosted [Rust CI](https://github.com/nijaru/chassis/actions/runs/43344008775) passed all seven jobs at this exact source revision. [CLAP Conformance](https://github.com/nijaru/chassis/actions/runs/43344008842) passed on Linux, Windows and macOS; every job's build, native packaging, corrected pinned-validator tests, four validations and separate five-second two-worker fuzz passes were inspected. The same four exports were independently rebuilt, packaged, validated and fuzzed locally on macOS with Rust 1.98.0. All sixteen validator runs reported zero failures and zero warnings; all sixteen bounded fuzz passes succeeded. Windows retained its additional platform-inapplicable `scan-rtld-now` skip. This does not qualify production-DAW behavior, representative denormal cost or new timing guarantees.

**M2 remains open.** External CLAP flush ingress is repaired; instance-lifetime product submission, coherent normalized provenance, gesture closure reservations and ordered delivery under output refusal remain the [next slice](../roadmap.md#m2--complete-control-handling). The synchronous core effects are still undelivered records, not a shared endpoint or host receipt. This record qualifies the source revision above, not its later evidence-only documentation commit.

### Synchronous headless controls — 2026-11-12

At code revision `d8cbb2cb122676cc2caf7e1e57cd9cda2b376358` on macOS 26.7.2 arm64:

- 320 workspace tests, including doctests, passed on stable Rust 1.99.1 and CI-baseline Rust 1.98.0, with no failures or ignored tests. Formatting and strict all-feature/all-target Clippy passed on both compilers; warning-denied rustdoc, 163 first-party local Markdown paths and diff checks passed. Local `cargo-deny` 0.19.0 passed with unused-license-allowance warnings; `cargo-machete` 0.9.1 found no unused dependencies. Versions, dependencies, audited Clack source, validator pin and CHSS bytes are unchanged.
- The public [headless fixture](../../crates/chassis-runtime/tests/support/control_protocol.rs) protects local Begin/Value/End effects, discrete typed edits, explicit external ingress without echo, exact normalized observations, equal plain-write provenance invalidation, foreign/ended tokens, invalid mappings, and stopped/inactive control. Complete loads revoke changes but preserve matching End, including identical replacement; rejected loads preserve authority. Reset/reactivation retain gestures, while custom-resource replacement separates desired/saveable controls from frozen consumed DSP. Explicit closure handles live, stale and abandoned tokens without waiting for audio. A private unit case checks terminal serial exhaustion without wrapping or losing closure.
- Gesture metadata is optional and outside both canonical parameter storage and active DSP. First-use provisioning, state-load invalidation and session closure are non-realtime `O(P)` work/storage for `P` parameters; returned per-operation effects have a fixed bound of three. No process-time gesture scan, queue or subscription was added. The existing 1,000 scalar plus 1,000 compact timed callback probe now keeps a gesture active and reads latest observations inside its tracked region: **zero allocations/deallocations**. Gesture preparation/closure and handle destruction remain outside that callback qualification.
- Strict-provenance, default-Stacked-Borrows Miri `0.1.0 (9c5648833e 2026-11-10)` passed 33 functional cases in the allocation-test binary and the new serial-exhaustion unit case. The eight new headless cases were rerun after exact-bit assertion adjustments for the baseline compiler's Clippy; the long parent heap probe ran natively. Independent review found no implementation blocker and clarified that complete effect delivery must serialize against all further mutation, including reentrant loads/external input and automation completion. Read-only queries may reenter; returned immutable effects are not a runtime-managed outbox.

Hosted [Rust CI](https://github.com/nijaru/chassis/actions/runs/43254464693) passed all seven jobs at this exact source revision. The Linux and Windows jobs of [CLAP Conformance](https://github.com/nijaru/chassis/actions/runs/43254464670) passed, including release builds, native packaging, pinned-validator validation and separate five-second two-worker fuzzing of all four exports. The hosted macOS job was cancelled without executing a step: GitHub reported “The job was not acquired by Runner of type hosted even after multiple attempts,” with runner ID zero. Consequently the aggregate workflow concluded **failure**, not success; this is a runner-acquisition failure, not a validator result. The same workflow commands were run locally on macOS with Rust 1.98.0, including the pinned validator's corrected-source tests, release packaging, all four validations and all four bounded fuzz passes; all succeeded. The twelve validator runs across Linux, Windows and local macOS reported zero failures and zero warnings. Windows retained its additional platform-inapplicable `scan-rtld-now` skip. Local macOS evidence is separate from hosted CI and is not a representative performance or floating-point-environment qualification.

**M2 remains open.** The synchronous protocol returns undelivered effects under caller-owned serialization. The [next slice](../roadmap.md#m2--complete-control-handling) is instance-lifetime CLAP product submission and bounded deferred delivery, including output refusal, closure reservations, state/reentry precedence and the existing void-flush contention-loss path. This record does not qualify asynchronous control delivery or claim new production-DAW/timing evidence. It qualifies the source revision above, not its later evidence-only documentation commit.

### Compact timed normalized trajectories — 2026-11-12

At code revision `ddea6d96de1cff202a4c55f129d5a4ba17ae9bd9` on macOS 26.7.2 arm64:

- 311 workspace tests, including doctests, passed on stable Rust 1.99.1 and CI-baseline Rust 1.98.0, with no failures or ignored tests. Formatting and strict all-feature/all-target Clippy passed on both compilers; warning-denied rustdoc, first-party local Markdown paths and diff checks passed. Local `cargo-deny` 0.19.0 passed with unused-license-allowance warnings; `cargo-machete` 0.9.1 found no unused dependencies. Package versions, dependencies, audited Clack source, validator pin and CHSS bytes are unchanged.
- Production `NormalizedSet` / `NormalizedLinear` points share the existing bounded ordered stream with plain controls and modulation. Borrowed float cursors interpolate coordinates before forward mapping, then compose plain modulation/clamping. Canonical provenance or an explicit normalized set supplies the anchor; plain points invalidate it even at equal values. No inverse supplies source history. Endpoint preflight stages fixed-width completion pairs before DSP; successful tail completion commits them without an author mapper call. Normalized admission is structurally `O(P + E)` with setup-allocated `O(P)` scratch; plain-only batches avoid a scratch sweep. This is a work/storage bound, not a timing result.
- Ten new cases exercise public-runtime audio across nonlinear and flat mappings, mixed domains, same-offset incoming ramps/overwrites, identical-load reseeding, admission-versus-completion ownership, cursor cloning/query errors, plain-only cursor rejection, multi-parameter/discrete completion, and clipping/partition invariance. Invalid overwritten endpoints reject before DSP; valid endpoints with NaN/out-of-domain interiors fail when queried and retain the prior canonical pair. Product errors and post-DSP tail panic publish neither field; damaged processors are abandoned. Frozen-resource DSP keeps its original pair while desired-source events are checked but withheld. A completion-probe mapper explicitly fails if invoked after DSP.
- The nine prior source-contract cases now compare independent source mathematics and bounded dense expansion with compact **production** mapped cursors. The dense reference remains explicitly bounded, not the default normalized path. A further 1,000 compact timed callbacks run alongside the existing 1,000 normalized scalar callbacks, including an exact eight-event batch mixing normalized points, plain overrides and all four typed value families. The serial TLS probe records **zero allocations/deallocations**, including rejected mapped endpoint admission; entering the non-realtime inverse would fail. Cursor cloning borrows metadata and never clones/releases an owning mapper.
- Strict-provenance, default-Stacked-Borrows Miri `0.1.0 (9c5648833e 2026-11-10)` passed all 25 functional cases in the allocation-test binary: ten new timed cases, six scalar cases and nine source-reference cases. The long parent allocation test ran natively, not under Miri. Independent design and code review found no material unresolved issue. Neither admission probes, tests nor reviews certify arbitrary author mappers' realtime bounds or whole-domain validity; consumed outputs remain checked.

Hosted [Rust CI](https://github.com/nijaru/chassis/actions/runs/43245608410) and [CLAP Conformance](https://github.com/nijaru/chassis/actions/runs/43245609098) succeeded at this exact source revision. All seven Rust jobs and all three CLAP jobs were inspected, including build, native packaging, pinned-validator, validation and bounded fuzz steps. Every platform rebuilt and validated all four exports and separately fuzzed each for five seconds with two workers. All twelve validator runs reported zero failures and zero warnings; Windows retained its additional platform-inapplicable `scan-rtld-now` skip. A warning-free shared-runner result does not establish representative denormal cost or close the existing [floating-point environment qualification](runtime-services.md#denormals--floating-point-environment). These checks qualify the existing CLAP deployment, not a normalized-source adapter.

**M2 remains open.** Timed normalized handling and explicit reseeding are implemented; typed control origins, gestures, observation and echo-safe publication are next in [the roadmap](../roadmap.md#m2--complete-control-handling). No new timing or production-DAW evidence was collected; historical performance does not qualify these changed paths. No normalized-source format adapter is claimed. This record qualifies the source revision above, not its later evidence-only documentation commit.

### Prepared float mapping and normalized scalar provenance — 2026-11-12

At code revision `5f8febdc89e1ce72d96715e8cec53e1931ebaafe` on macOS 26.7.2 arm64:

- 301 workspace tests, including doctests, passed on stable Rust 1.99.1 and CI-baseline Rust 1.98.0, with no failures or ignored tests. Formatting and strict all-feature/all-target Clippy passed on both compilers; warning-denied rustdoc, first-party local Markdown paths and diff checks passed. Local `cargo-deny` 0.19.0 passed with unused-license-allowance warnings; `cargo-machete` 0.9.1 found no unused dependencies. Package versions, dependencies, audited Clack source, validator pin and CHSS bytes are unchanged.
- `FloatMapping` now owns both float-normalization directions, separately from non-realtime text policy. All normalization-policy callers were migrated without shims, including the conformance product's exact square/square-root taper. The robust default linear and built-in discrete arithmetic moved without changing its formulas; existing extreme/subnormal/constant-domain and full-width integer rounding tests remain passing. Forward realtime bounds and whole-domain validity are author obligations, not properties certified by admission probes. Deliberately invalid interior outputs demonstrate per-use rejection without canonical mutation.
- Six new public-runtime cases protect exact normalized scalar provenance, non-injective mappings, representative presentation without cache filling, every plain mutation route including equal-value edits, failed input/output admission, identical and invalid complete-state loads, frozen-resource projection, reset/reactivation, mapper configuration drift and successful versus failed endpoint completion. Desired edits and repeated loads never retarget the first frozen base/coordinate pair. Process error and post-DSP tail panic retain the prior pair; damaged DSP is abandoned, not resumed.
- Another 1,000 native callbacks include dense normalized edits through custom plateau and default linear mappings, actual public-runtime DSP, and repeated invalid coordinate/index/type/mapped-output rejection. The serial TLS probe records **zero allocations/deallocations** throughout the tracked work. The non-realtime inverse would fail if entered on that thread. No owning mapper clone/drop occurs in dense mutation; metadata remains retained by the instance schema/store.
- Strict-provenance, default-Stacked-Borrows Miri `0.1.0 (9c5648833e 2026-11-10)` passed all fifteen functional cases in the allocation-test binary: six new scalar cases and nine migrated source-contract cases. The long parent allocation qualification ran natively, not under Miri. Independent code review found no material scalar ownership or lifecycle issue; neither review nor tests certify arbitrary author mappings.

Hosted [Rust CI](https://github.com/nijaru/chassis/actions/runs/43237807336) and [CLAP Conformance](https://github.com/nijaru/chassis/actions/runs/43237806753) succeeded at this exact source revision. All seven Rust jobs and all three CLAP jobs were inspected, including successful build, native packaging, pinned-validator, validation and bounded fuzz steps. Each platform rebuilt and validated all four exports and separately fuzzed each for five seconds with two workers. All validator runs had zero failures; macOS and Windows had zero warnings. Linux retained denormal-input warnings in conformance and delayed processing, measured at 5.57× and 6.48× normal-input time on shared runners. These observations do not establish a causal regression or representative cost; denormal performance remains unqualified under the existing [floating-point environment policy](runtime-services.md#denormals--floating-point-environment). Windows retained its additional platform-inapplicable `scan-rtld-now` skip. These format results do not qualify a normalized-source adapter.

**M2 remains open.** Normalized scalar admission immediately establishes canonical base and coordinate; it is not timed source completion. Timed normalized trajectories, explicit anchoring after unknown provenance, source ordering/budgets and completed-coordinate publication are next in [the roadmap](../roadmap.md#m2--complete-control-handling), followed by control origins/gestures. No new timing or production-DAW evidence was collected; historical performance does not qualify these changed paths. This record qualifies the source revision above, not its later evidence-only documentation commit.

### Source-domain trajectory reference proof — 2026-11-12

At code revision `0bebec50f1a406e005d53b4062fdc8a5a83f2d93` on macOS 26.7.2 arm64:

- 295 workspace tests, including doctests, passed on stable Rust 1.99.1 and CI-baseline Rust 1.98.0, with no failures or ignored tests. Formatting and strict all-feature/all-target Clippy passed on both compilers; warning-denied rustdoc, first-party local Markdown paths and diff checks passed. Local `cargo-deny` 0.19.0 passed with unused-license-allowance warnings; `cargo-machete` 0.9.1 found no unused dependencies. Production code, dependencies, audited source, package versions and pins are unchanged.
- The [private source-contract fixture](../../crates/chassis-runtime/tests/support/trajectory_portability.rs) independently implements the normalized queue mathematics cited in the [trajectory contract](parameters-state.md#trajectory-portability-before-stabilization), not the source SDK or ABI. An independent barycentric oracle and analytical goldens distinguish nonlinear mapping from previous-sample anchoring. Compact source-coordinate clipping and dense mapped-plain conversion through the actual public runtime agree across rising/falling curves, unequal block partitions, one-frame blocks, separated interior knots with slope reversal, adjacent-sample jumps and held tails. Independently computed interiors use absolute `1e-12` tolerance; exact binary goldens and retained coordinates use exact comparisons.
- Admission has separate bounds for two queues, eight total source points, sixteen frames and eight supplemental modulation inputs. Literal expansion also checks the actual activated output-event bound, including modulation. Tests cover exact fits, one-over rejection, reversed independent-queue order, malformed sources, runtime schema rejection and product failure after audio mutation. Failed consumption publishes neither source carry nor completed base values; already-written audio is not rolled back and damaged DSP is abandoned. Fresh-runtime state reopen retains mapped plain base, not the source coordinate or held modulation.
- Independent review found that supplemental plain events could override the mapped base while the fixture retained a different source coordinate. The regression failed before narrowing supplemental admission to modulation only. Arbitrary plain edits and state-load coordinate reseeding remain a production design gate, not a claimed fixture capability.
- A further 1,000 callbacks include source validation and literal conversion of two sixteen-frame queues, one plain modulation event and public-runtime DSP: exactly 33 events against the activated bound of 33. Source-limit and 34-event rejection are also measured. The serial TLS allocator probe records **zero callback allocations/deallocations**; presentation-policy hooks would fail if entered on that thread. This qualifies the bounded dense path, not a general prepared mapper or performance.
- Strict-provenance, default-Stacked-Borrows Miri `0.1.0 (9c5648833e 2026-11-10)` passed all nine new functional source-proof cases. The long parent heap-qualification test ran natively, not under Miri; neither result qualifies the whole workspace or a future source adapter.

Hosted [Rust CI](https://github.com/nijaru/chassis/actions/runs/43222256187) and [CLAP Conformance](https://github.com/nijaru/chassis/actions/runs/43222256153) succeeded at this exact source revision. All seven Rust jobs and all three CLAP jobs were inspected, including successful build, packaging, pinned-validator, validation and fuzz steps. Each platform rebuilt and validated the four unchanged exports and separately fuzzed each for five seconds with two workers. There were zero validator failures. Linux reported denormal-input warnings for conformance and delayed processing at 2.82× and 2.45× normal-input time; Windows reported one conformance warning at 2.38×. macOS reported no warnings. Windows retained the extra platform-inapplicable `scan-rtld-now` skip. These shared-VM observations leave denormal performance unqualified under the existing [floating-point environment policy](runtime-services.md#denormals--floating-point-environment); green jobs do not close that limitation. These format checks do not qualify a normalized-source adapter.

**M2 remains open.** This establishes the reference-backed direction, not production normalized automation, a general realtime mapping API, control gestures/origins or another plugin adapter. Prepared mapping admission and consumed-coordinate ownership across plain edits, state loads and resource generations are next in [the roadmap](../roadmap.md#m2--complete-control-handling). No new real-host or timing evidence was collected; the existing M1 performance limitations remain. This record qualifies the source revision above, not its later evidence-only documentation commit.

### Fixed-resource execution costs and M1 exit — 2026-11-12

At code revision `8c683fe87b06d0d6e19e0e69c06dbd07e502e1ca` on macOS 26.7.2 arm64:

- 286 workspace tests, including doctests, passed on stable Rust 1.99.1 and CI-baseline Rust 1.98.0, without failures or ignored tests. Formatting, strict all-feature/all-target Clippy on both compilers, warning-denied rustdoc and diff checks passed. Local `cargo-deny` 0.19.0 passed with unused-license-allowance warnings; `cargo-machete` 0.9.1 found no unused dependencies. This revision changes benchmark/test code only; production code, package versions and dependency pins are unchanged.
- The replacement benchmark consumes gain, wet/dry and linked-duck depth, each with base steps and global modulation, through bare ordinary slices, the public runtime and the actual CLAP process ABI. An independent per-frame rescan oracle checks exact native `f32`/`f64` audio, completed base values and event-free held modulation before timing. The full release matrix passed all 228 path/strategy/precision/workload preflights.
- A preflight regression reproduced the original six-event sparse stream becoming constant after steady-state carryover. The corrected twelve-event stream changes every effective parameter within repeated callbacks; both native regression tests and the benchmark enforce that invariant. The declared bound remains 64 combined base/modulation events.
- Strict-provenance, default-Stacked-Borrows Miri `0.1.0 (9c5648833 2026-11-10)` passed both new precision-specific workload tests, including tiny-block equal-offset events, exact in-place audio and the focused topology cases. They use owned raw CLAP pointer tables, not the pinned host helper's multiport builder. This extends focused boundary evidence, not whole-Clack qualification.
- Two full release timing runs established the workload-specific [cost evidence below](#realtime-allocation-and-performance). Shared frame-major control evaluation avoids the demonstrated repeated per-channel scans using existing APIs; no new helper, event index or scheduler was needed. The preceding lifecycle, state, allocation and capacity proofs remain applicable to unchanged production code.

Hosted [Rust CI](https://github.com/nijaru/chassis/actions/runs/43211194925) and [CLAP Conformance](https://github.com/nijaru/chassis/actions/runs/43211194947) succeeded at this exact revision. All seven Rust jobs and all three CLAP jobs were inspected, including build, packaging, pinned-validator, validation and fuzz steps. Every platform validated and separately fuzzed all four exports for five seconds with two workers. Validator results below are **passed / warnings / skipped**, with **zero failures** throughout:

| Runner | Conformance | Delayed | Notes | MIDI |
| --- | --- | --- | --- | --- |
| macOS | 35 / 0 / 9 | 21 / 0 / 23 | 37 / 0 / 7 | 34 / 0 / 10 |
| Linux | 34 / 1 / 9 | 20 / 1 / 23 | 37 / 0 / 7 | 34 / 0 / 10 |
| Windows | 34 / 0 / 10 | 20 / 0 / 24 | 36 / 0 / 8 | 33 / 0 / 11 |

Linux's warnings report denormal-input processing taking 4.22× and 4.47× the normal-input time in the conformance and delayed fixtures. These shared-VM timing observations do not establish their cause or representative cost; denormal performance is not qualified by a green job. The existing [floating-point environment policy](runtime-services.md#denormals--floating-point-environment) remains unchanged: no automatic process guard is supplied. Recheck this limitation during cross-platform M4 cost qualification before making broader performance claims. Windows additionally skips the platform-inapplicable `scan-rtld-now` test.

**M1's documented fixed-resource subset is usable at this revision**, within the [boundary below](#fixed-resource-subset-boundary). State/control recall, supported lifecycle/failure and capacity behavior, public authoring/composition, and useful-DSP costs have matching evidence. This is not core stability, an API/CHSS compatibility promise, or a release. M2's portable trajectories and headless control origins/gestures are next; compatible resource adoption remains M3, and current real-host, integrated performance and compatibility qualification remain M4. No production DAW scenario or individual callback-tail measurement was repeated. This record qualifies the source revision above, not its later documentation commit.

### Fixed-resource public proof and state-stream ownership — 2026-11-12

At code revision `ac00a47ece851ec4b73fc3e63519d670d0c5b01d` on macOS 26.7.2 arm64, including the fixed-resource proof introduced by `3624d8a311df847a90703aca9e8b108364cb3eeb`:

- 284 workspace tests, including doctests, passed on stable Rust 1.99.1 and CI-baseline Rust 1.98.0, with no failures or ignored tests. Workspace and changed vendor-source formatting, strict all-feature/all-target Clippy on both compilers, warning-denied rustdoc, release workspace build, first-party local Markdown paths and diff checks passed. Local `cargo-deny` 0.19.0 passed with unused-license-allowance warnings; `cargo-machete` 0.9.1 found no unused dependencies. Package versions, dependency versions, the Clack pin, and the validator pin and its three patches are unchanged; the reviewed local Clack stream correction is new.
- Actual-entry activation regressions inject factory, latency-query and tail-query panics. Each preserves byte-identical desired state and held modulation, publishes no active metadata, destroys exactly the processors constructed, and permits same-instance retry and real processing. Core DSP/tail panic regressions preserve completed base/modulation/tail endpoints while retaining already-emitted output; damaged DSP is abandoned, not resumed.
- A public-runtime workload performs linked stereo processing with a real stereo sidechain and two timed typed controls, then composes two independent instances through caller-owned buffers. All 1,000 chained blocks (2,000 callbacks) match independently derived intermediate/final audio with zero measured callback allocations/deallocations and unchanged input. This is separate-buffer `f64` embedding evidence, not a graph, a new CLAP export or timing evidence.
- Deterministic telemetry checks reject busy/exhausted publication without writes, bound reads of a deliberately stalled writer, and preserve the last accepted display snapshot until a coherent new generation succeeds. Failed scratch contents are not accepted as display state.
- Final strict-provenance, default-Stacked-Borrows Miri exposed a real unique-borrow violation in pinned Clack state save: the ABI loans a const descriptor, but the wrapper cast it to `&mut`. Scoped locally owned input/output forwarders now retain the original descriptor/context and return values; mutable raw-field access requires unsafe code. Both state wrappers and the adjacent, unregistered state-context callers are migrated. The [audit](../research/clack-pinned-adapter-audit.md#state-stream-ownership--reviewed-2026-11-12) owns the exact source delta and separate compile-only state-context check.
- Miri `0.1.0 (9c5648833 2026-11-10)` passed five focused tests: three read-only stream-descriptor regressions and actual-entry activation/save and migration/load tests. These cover partial transfers, EOF/errors, absent callbacks, safe wrapper replacement and working original callbacks afterward. Separately, four negative stream API doctests reject lifetime escape and safe raw-field mutation, and the corrected extension-authoring example compiles, on both checked compilers. These vendor doctests are not included in the 284 workspace count; neither these runs nor the previous Miri baselines qualify all Clack or the whole workspace.
- All four rebuilt packaged artifacts passed the unchanged corrected pinned validator and separate five-second, two-worker fuzz runs: conformance **35 passed / 0 failed / 9 skipped**, delayed probe **21 / 0 / 23**, note probe **37 / 0 / 7**, MIDI probe **34 / 0 / 10**. A fresh installer build passed all three validator binary regressions.

Hosted [Rust CI](https://github.com/nijaru/chassis/actions/runs/43192625279) and [CLAP Conformance](https://github.com/nijaru/chassis/actions/runs/43192624334) succeeded at this exact code revision. All seven Rust jobs and all three Linux/macOS/Windows CLAP jobs were checked individually, including their build, packaging, pinned-validator, validation and fuzz steps. Each CLAP job validated and fuzzed all four exports.

At this baseline, M1 remained open for the useful-DSP cost comparisons subsequently recorded above. No production DAW scenario or representative performance run was repeated at this revision. This evidence-only follow-up records the code revisions above, not its own later documentation commit; API and CHSS compatibility remain provisional.

### Fixed-resource capacity and reset failures — 2026-11-12

At code revision `f5841f64866fe41633de25bdea90db5eaa2cf3b1` on macOS 26.7.2 arm64:

- 278 workspace tests, including doctests, passed on stable Rust 1.99.1 and CI-baseline Rust 1.98.0. Formatting, strict all-feature/all-target Clippy on both compilers, warning-denied rustdoc, release workspace build, first-party local Markdown paths, and diff checks passed. Local `cargo-deny` 0.19.0 passed with unused-license-allowance warnings; `cargo-machete` 0.9.1 found no unused dependencies. Package versions, dependencies, audited Clack source, and the corrected validator pin are unchanged.
- Three actual-entry state regressions failed before the fix: unselected oversized choice IDs, custom loads that fit selected values but leave insufficient room for later choices, and migrations expanding beyond the fixed save budget. Admission now reserves the longest UTF-8 ID of every independent choice with each custom candidate before publication. Tests cover per-payload and combined limits, unchanged state on rejection, an exact-limit save after both controls change, and byte-identical reopen. Migration/custom semantic admission is checked independently from deployment capacity rejection.
- Allocation-free codec size preflight shares encoding admission and matches actual written byte lengths for empty, all-value, and multibyte documents. Existing golden bytes remain unchanged. The new admission work runs off-thread; scalar callbacks do not inspect or own custom payloads, and save serializes accepted state unchanged.
- An oversized SysEx attempt reproduced leaving byte capacity available for another payload. It now exhausts the remaining byte budget before returning rejection, never reaches the sink, and does not prevent a short MIDI event while count capacity remains.
- A reset panic reproduced subsequent product DSP entry through the actual process ABI. Both precision wrappers now retain a failure latch through reset or post-reset tail-query unwinds, reject further start/process calls, and skip repeated product reset calls. All four wrapper/panic-stage cases preserve the prior tail, retain processor ownership until deactivation, destroy exactly once, and allow fresh activation and successful reset. This protects failure containment, not realtime-safe panic unwinding or safe continuation of damaged DSP.
- All four rebuilt packaged artifacts passed the unchanged corrected pinned validator and separate five-second, two-worker fuzz runs: conformance **35 passed / 0 failed / 9 skipped**, delayed probe **21 / 0 / 23**, note probe **37 / 0 / 7**, MIDI probe **34 / 0 / 10**. A fresh installer build passed all three validator binary regressions.

Hosted [Rust CI](https://github.com/nijaru/chassis/actions/runs/43178602504) and [CLAP Conformance](https://github.com/nijaru/chassis/actions/runs/43178602515) succeeded at this exact code revision. All seven Rust jobs and all three Linux/macOS/Windows CLAP jobs were checked individually; each CLAP job packaged, validated, and fuzzed all four exports.

M1 remains open for the failure cases and fixed-resource public-API/authoring-cost proof in [the roadmap](../roadmap.md#m1--dependable-fixed-resource-dsp). No production DAW scenario, representative performance run, or Miri qualification was repeated. This evidence-only follow-up records the code revision above; API and CHSS compatibility remain provisional.

### Independent parameter-domain state validity — 2026-11-12

At code revision `5d15cc5d3386475a6b198d32dd4f2451e6796d03` on macOS 26.7.2 arm64:

- 272 workspace tests, including doctests, passed on stable Rust 1.99.1 and CI-baseline Rust 1.98.0. Formatting, strict all-feature/all-target Clippy on both compilers, warning-denied rustdoc, release workspace build, first-party local Markdown paths, and diff checks passed. Local `cargo-deny` 0.19.0 passed with unused-license-allowance warnings; `cargo-machete` 0.9.1 found no unused dependencies. Dependencies, package versions, audited Clack source, and the validator pin and its three patches are unchanged.
- Direct-control and successful-automation regressions reproduced save succeeding followed by same-policy reload rejection before the fix. An actual CLAP-entry regression independently reproduced inactive flush accepting `0.75` in a declared `0..=1` domain, saving it, then rejecting it on reopen. All now preserve exact desired state through reopen and activation. Direct embedding also checks the selected DSP output after activation.
- `Component::validate_custom_state` replaces complete parameter/custom validation without a shim. Descriptor domains define independently valid parameters; custom policy still rejects missing, unknown, and invalid custom fields before either candidate is published. Borrowed-definition admission, schema drift, adjacent migrations, and failure-atomic rejection remain covered.
- The absolute-selector fixtures now require both addressable table slots. Old and new outputs distinguish leaked controls without invalid addressing or a fallback counter. Reversion, reset, desired-only edits, held modulation, in-flight completion races, and 1,000-block pending-resource allocation/deallocation checks remain protected. The parameter-only fixture also now activates its own valid defaults; that assertion reproduced its former fixture-only panic before correction.
- All four rebuilt packaged artifacts passed the unchanged corrected pinned validator and separate five-second, two-worker fuzz runs: conformance **35 passed / 0 failed / 9 skipped**, delayed probe **21 / 0 / 23**, note probe **37 / 0 / 7**, MIDI probe **34 / 0 / 10**. A fresh installer build passed all three validator binary regressions.

Hosted [Rust CI](https://github.com/nijaru/chassis/actions/runs/43162535324) and [CLAP Conformance](https://github.com/nijaru/chassis/actions/runs/43162535333) succeeded at `13f4c1c763c3ce6f7ee67e9c1e0bab5c1215ba1e`, which differs from the code revision above only by the initial qualification record. All seven Rust jobs and all three Linux/macOS/Windows CLAP jobs were checked individually. Each CLAP job packaged, validated, and fuzzed all four exports.

This closes the semantic state-validity slice, not M1 or the core-stability gates. Lifecycle/failure and capacity qualification remain, including checking fixed deployment state budgets across all admitted choice IDs and custom payloads rather than defaults alone. No production DAW scenario, representative performance run, or Miri qualification was repeated. This evidence-only follow-up records the revisions above, not its own later documentation commit; API and CHSS compatibility remain provisional.

### DSP authoring API redesign — 2026-10-30

At code revision `99fc0c664d3f8b9b3df253a3aa0b399cc8b005cc` on macOS 26.6.2 arm64:

- 268 workspace tests, including doctests, passed on stable Rust 1.99.1 and CI-baseline Rust 1.98.0. Formatting, strict all-feature/all-target Clippy on both compilers, warning-denied rustdoc, release workspace build, and diff checks passed. Local `cargo-deny` 0.19.0 passed with unused-license-allowance warnings; `cargo-machete` 0.9.1 found no unused dependencies. Dependencies, package versions, audited Clack source, and the validator pin and its three existing patches are unchanged.
- Safe channel enum views support simultaneous separate input/output slices. Scoped lazy iterators also permit multiple channel views to coexist for linked DSP without collecting channels or copying input to scratch. A split-source mid/side transform exercises this borrowing contract; a compile-fail doctest prevents sample views escaping the traversal. Complete topology and sample dimensions share one activation-bounded admission pass, without repeated context validation.
- Typed parameter handles resolve kind, float domain, and modulation capability during setup. Tests cover unknown/wrong-type lookup, typed values, discrete timing/source order, and invalid cursor queries. The exported gain fixture consumes typed float/Boolean trajectories, while resource-backed tests exercise frozen consumed base/modulation independently of newer desired controls. Existing f32/f64 callback instrumentation measures zero allocations/deallocations for accepted processing and dimension/topology rejection, including pending-resource callbacks using typed handles.
- Complete instance persistence remains failure-atomic across identity/schema checks, migrations, parameter completeness, custom policy, and deferred reactivation. The CHSS golden fixture retains byte-identical encoding. Parameter-only store persistence is removed rather than retained as an alternate partial-load path.
- Default-Stacked-Borrows Miri `0.1.0 (16d1ffac17 2026-10-26)` passed 13 focused checks: the scoped cross-channel test, both raw f32/f64 topology cases, eight semantic-state/resource-transition tests, and two actual metadata ABI tests covering both precision factories. The latter check every descriptor field, optional defaults, feature termination, and retained C-string ownership. This is focused boundary evidence, not whole-workspace or whole-Clack qualification.
- All four rebuilt packaged artifacts passed the unchanged corrected pinned validator and separate five-second, two-worker fuzz runs: conformance **35 passed / 0 failed / 9 skipped**, delayed probe **21 / 0 / 23**, note probe **37 / 0 / 7**, MIDI probe **34 / 0 / 10**.

Hosted [Rust CI](https://github.com/nijaru/chassis/actions/runs/41112539280) and [CLAP Conformance](https://github.com/nijaru/chassis/actions/runs/41112539279) succeeded at this exact code revision. All seven Rust jobs and all three Linux/macOS/Windows CLAP jobs were checked individually. Each CLAP job packaged, validated, and fuzzed all four exports.

The redesign replaces unpublished APIs without compatibility shims. Typed handles remain schema-local, not portable cross-schema identities. Channel traversal uses scoped dynamic dispatch rather than exposing backend-source generics; no new performance claim is made. No production DAW scenario or representative performance run was repeated. This evidence-only follow-up records the code revision above, not its own later documentation commit.

### Musical block-start transport — 2026-10-30

At code revision `95ad51326028c8a9d9c22c2f42d5927461b5785e` on macOS 26.6.2 arm64:

- 262 workspace tests, including doctests, passed on stable Rust 1.99.1 and CI-baseline Rust 1.98.0. Formatting, strict all-feature/all-target Clippy on both compilers, warning-denied rustdoc, release workspace build, local Markdown paths, and diff checks passed.
- Local `cargo-deny` 0.19.0 passed with unused-license-allowance warnings; `cargo-machete` 0.9.1 found no unused dependencies. Dependencies, package versions, audited Clack source, and the pinned validator and its three existing patches are unchanged.
- Core tests cover independently available signed timelines, known inactive loops, equal endpoints, and rejection of invalid tempo/slope, positions, meter, and loop ranges. Existing runtime callers now borrow validated snapshots rather than copying transport into each context.
- Three actual process-ABI cases cover every projected field, independent flags, negative/stopped positions, seeks, null transport, unavailable poisoned storage, and no fabricated project sample clock. Invalid optional BPM and its dependent slope become unavailable, preserving the adapter's prior recovery contract. Malformed available meter, active loops, or slope with valid BPM reject before DSP; source fixed-point ordering catches reversed endpoints even when floating projection would collapse them. Accepted and rejected callbacks measured zero allocations/deallocations, and rejection preserved untouched output.
- Default-Stacked-Borrows Miri `0.1.0 (16d1ffac17 2026-10-26)` passed all three actual ABI cases, including the final fixture lifecycle cleanup. An optional native source-order mutation probe was blocked before `main` in macOS `dyld`, including with `--list`; no failing-before result is claimed. Source was restored before final Miri and Clippy checks.
- All four rebuilt packaged artifacts passed the unchanged corrected pinned validator and separate five-second, two-worker fuzz runs: conformance **35 passed / 0 failed / 9 skipped**, delayed probe **21 / 0 / 23**, note probe **37 / 0 / 7**, MIDI probe **34 / 0 / 10**.

Qualification corrected loop availability at the adapter: inactive CLAP endpoints are unspecified and deliberately poisoned by the validator. Fuzzing also exposed advertised negative BPM after decreasing ramps; CLAP's header does not specify a positive bound. Retaining the existing optional-BPM recovery, with direct adversarial ABI coverage and strict core validation, resolved this without changing the generator or removing decreasing-tempo coverage.

Hosted [Rust CI](https://github.com/nijaru/chassis/actions/runs/41048341806) and [CLAP Conformance](https://github.com/nijaru/chassis/actions/runs/41048341782) succeeded at this exact code revision. All seven Rust jobs and all three Linux/macOS/Windows CLAP jobs were checked individually. The final fixture ran natively in hosted workspace tests; each CLAP job packaged, validated, and fuzzed all four exports with the unchanged corrected validator.

This qualifies block-start observations, not timestamped `CLAP_EVENT_TRANSPORT` updates, a transport clock engine, or a new format. No production DAW scenario or representative performance run was repeated. This evidence-only follow-up records the code revision above; it does not qualify its own later documentation commit.

### MIDI 2/UMP transport — 2026-10-30

At code revision `88c884b8e6974de7db433a8759fcc65e3f4b0ff7` on macOS 26.6.2 arm64:

- 258 workspace tests passed on stable Rust 1.99.1 and CI-baseline Rust 1.98.0. Formatting, strict all-feature/all-target Clippy on both compilers, warning-denied rustdoc, release workspace build, shell syntax, local Markdown paths, and diff checks passed. The initial hosted run caught a missing rustdoc backtick; the final revision corrects it without changing runtime behavior.
- Local `cargo-deny` 0.19.0 passed with unused-license-allowance warnings; `cargo-machete` 0.9.1 found no unused dependencies. Dependency versions, package versions, and the audited Clack revision are unchanged.
- Eight actual exported MIDI ABI cases cover the prior MIDI 1/SysEx path plus UMP. All 16 message-type nibbles round-trip arbitrary four-word storage, including unused words, through two independently mapped routes with explicit timestamps and both defined annotations. Mixed short/SysEx/UMP/control traffic preserves equal-offset list order and cross-block control completion.
- Exact-size, flags, timing, unknown-port, and incompatible-dialect cases reject the whole batch before DSP. Fatal host rejection preserves prior output without completing controls. Core tests cover per-message input/output capabilities, shared note/MIDI ordering, UMP surviving resource-gated parameter withholding, and essential failure retaining neither base/modulation endpoints nor new tail metadata. A MIDI 2-only setup admits UMP with zero SysEx capacity but rejects missing or excessive event capacity.
- Accepted 1,024-UMP and mixed short/SysEx/UMP callbacks, independent overflows, and the existing simultaneous 2,048-record maximum batch allocated and deallocated nothing. Fixed UMP words use the common MIDI count bound, not SysEx bytes. The direct-runtime mixed callback probe includes UMP across 1,000 successful callbacks and essential-output failure.
- Default-Stacked-Borrows Miri `0.1.0 (16d1ffac17 2026-10-26)` passed seven focused actual ABI cases, two private MIDI projection cases, MIDI 2-only zero-SysEx setup, and the zero-audio regression. Maximum-size stress ran natively on both compilers, not under Miri; focused invalid-nonnull over-budget payload rejection remains included.
- The isolated validator's MIDI 2-only port-selection regression failed its original generator's 1,024-retry panic and passed the correction. A fresh installer run applied all three reviewed patches and passed all three binary regressions on Rust 1.98.0. The correction adds no UMP or SysEx generation; fidelity evidence comes from the actual ABI/Miri cases, not validator traffic.
- All four rebuilt packaged artifacts passed the corrected pinned validator and separate five-second, two-worker fuzz runs: conformance **35 passed / 0 failed / 9 skipped**, delayed probe **21 / 0 / 23**, note probe **37 / 0 / 7**, MIDI probe **34 / 0 / 10**.

Hosted [Rust CI](https://github.com/nijaru/chassis/actions/runs/41023972175) and [CLAP Conformance](https://github.com/nijaru/chassis/actions/runs/41023972106) completed successfully at this exact code revision. Every one of seven Rust jobs and all three Linux/macOS/Windows CLAP jobs was checked individually; the latter packaged, validated, and fuzzed all four exports with the isolated corrected validator.

The [MIDI 2 boundary audit](../research/clack-pinned-adapter-audit.md#midi-2ump-boundary--reviewed-2026-10-30) records the same-pin `Midi2Event` C-layout correction and opaque numeric-word projection. This qualifies bounded four-word transport, not UMP stream parsing, MIDI 2 device/protocol compliance, or new production DAW/performance support. No production DAW or representative performance run was repeated. This evidence-only follow-up records the code revision above; it does not qualify its own later documentation commit.

### MIDI 1/SysEx and shared output — 2026-10-30

At code revision `b833b02989fb0d3317e119775f9e89b4bb1e8f97` on macOS 26.6.2 arm64:

- 254 workspace tests passed on stable Rust 1.99.1 and CI-baseline Rust 1.98.0. Formatting, strict all-feature/all-target Clippy on both compilers, warning-denied rustdoc, release workspace build, shell syntax, local Markdown paths, and diff checks passed.
- Local `cargo-deny` 0.19.0 passed with unused-license-allowance warnings; `cargo-machete` 0.9.1 found no unused dependencies. Hosted policy tooling used the configured newer pins.
- Seven actual exported MIDI ABI tests covered opaque fixed bytes and SysEx boundaries, independent port maps, both defined flags, equal-time controls, cross-block completion, malformed/over-budget rejection before DSP, and fatal first/later output backpressure. The host deep-copied payloads during push and retained their contents after source mutation/destruction. Maximum accepted/rejected callbacks allocated and deallocated nothing, including 1,024 MIDI records, 64 KiB SysEx, 512 controls, and 512 ignored records in one accepted 2,048-record batch.
- Default-Stacked-Borrows Miri `0.1.0 (16d1ffac17 2026-10-26)` passed six focused actual ABI cases, two private MIDI projection cases, and the zero-audio regression. The maximum-count stress case ran natively on both compilers, not under Miri. The focused over-budget case retained Miri protection for scalar rejection before even a nonnull invalid payload loan.
- The zero-audio regression failed the original sample-precision discovery. Empty topology now preserves the actual callback frame count without requiring dummy sample storage; unexpected audio descriptors still reject. An independent source review found no actionable core/adapter correctness findings; this is not a whole-Clack safety qualification.
- All four packaged artifacts passed the reviewed pinned validator and separate five-second, two-worker fuzz runs: conformance **35 passed / 0 failed / 9 skipped**, delayed probe **21 / 0 / 23**, note probe **37 / 0 / 7**, MIDI probe **34 / 0 / 10**. SysEx lifetime/ownership evidence comes from the actual ABI/Miri cases, not the validator's generator.

Hosted [Rust CI](https://github.com/nijaru/chassis/actions/runs/41015851376) and [CLAP Conformance](https://github.com/nijaru/chassis/actions/runs/41015851298) completed successfully at this exact code revision. Every one of seven Rust jobs and all three Linux/macOS/Windows CLAP matrix jobs was checked individually. The latter packaged, validated, and fuzzed all four exports.

The [MIDI boundary audit](../research/clack-pinned-adapter-audit.md#midi-1sysex-boundary--reviewed-2026-10-30) records the same-pin MIDI layout correction, scoped payload loans, C provider obligations, and unknown-flag rejection. MIDI 2/UMP was outside that revision's support. No production DAW or representative performance run was repeated; this record does not renew those older claims.

### Native notes, expression, and voice feedback — 2026-10-30

At code revision `8996b83b1bc018bfc4e3e2212c23e757f37f1cb4` on macOS 26.6.2 arm64:

- 234 workspace tests passed on stable Rust 1.99.1 and CI-baseline Rust 1.98.0. Formatting, strict all-feature/all-target Clippy on both compilers, warning-denied rustdoc, local Markdown paths, shell syntax, and release workspace build passed;
- `cargo deny check` 0.19.0 passed with unused-license-allowance warnings; `cargo machete` 0.9.1 found no unused dependencies. The new first-party fixture has a package-specific AGPL exception, without widening third-party license policy;
- core tests cover explicit mixed source order versus independent streams, withheld trajectories retaining note order, seven expression domains, bounded caller-owned output, direction/dialect checks, backpressure, and product errors committing neither endpoints nor new tail metadata;
- actual exported instrument tests cover native metadata and reversed host/schema port order, output-only f32/f64 audio, onset-sensitive mixed controls/expressions, zero-velocity on, exact raw wildcard admission, malformed records and overflow before DSP, original input-port feedback, and essential output rejection. Maximum 1,024-note, 512-parameter/512-note, and 1,024-expression callbacks in both precisions measured zero allocations/deallocations, as did malformed/over-bound rejection;
- the cross-block voice-end regression failed the earlier per-block debt clearing. Deferred wildcard feedback now survives until a matching live retrigger finishes. The expression round-trip regression failed without Clack's expression-ID decoding correction;
- default Stacked-Borrows Miri 0.1.0 (`16d1ffac17`, 2026-10-26) passed the native egress cast/round-trip test and seven selected actual-entry ABI cases, including both precisions, strict admission, deferred feedback, and output rejection. Maximum-load tests ran natively, not under Miri; these are focused checks, not whole-workspace or whole-Clack qualification;
- rebuilt packaged validator results were conformance 35 passed / 0 failed / 9 skipped, delayed probe 21 / 0 / 23, and note probe 37 / 0 / 7. All three five-second, two-worker fuzz runs passed. The unchanged validator pin includes both reviewed generator corrections; its native-expression domain regression failed the original ranges before correction.

Hosted [Rust CI](https://github.com/nijaru/chassis/actions/runs/41000008563) and [CLAP Conformance](https://github.com/nijaru/chassis/actions/runs/41000008593) succeeded at this exact source revision. All seven Rust jobs passed, including Loom and both portable-host jobs. Every Linux/macOS/Windows CLAP matrix job built the isolated corrected validator, packaged all three exports, and passed validation and bounded fuzz.

The [Clack audit](../research/clack-pinned-adapter-audit.md#native-note-boundary--reviewed-2026-10-30) records the same-pin expression layout/decoding delta and unused host-side note-port vtable limitation. No production DAW scenario or representative performance benchmark was rerun. MIDI dialects, per-note parameter modulation, scheduling/activity hints, and prepared resource adoption remain outside this qualification.

### Tail and timed bypass — 2026-10-30

At code revision `5d03a0f62f33af67b255a7abf9c537dca0b41555` on macOS 26.6.2 arm64:

- 215 workspace tests passed on stable Rust 1.99.1 and CI-baseline Rust 1.98.0. Formatting, strict all-feature/all-target Clippy on both compilers, warning-denied rustdoc, local Markdown paths, and release workspace build passed;
- `cargo deny check` 0.19.0 passed with unused-license-allowance warnings; `cargo machete` 0.9.1 found no unused dependencies. Hosted CI passed its separately pinned tools;
- core tests cover explicit unique Boolean bypass identity, stepped timing/source order, completed tail snapshots, failed validation and tail-hook panic atomicity, and an echo product preserving dry latency/existing wet tail through bypass and deferred custom-resource replacement;
- actual exported gain tests cover role flags, inactive/active flush, timed bypass, state/reset, mixed 512-event controls, overflow rejection, and 1,000 maximum-event callbacks in each precision with zero measured allocations/deallocations;
- tail ABI tests cover initialized inactive queries, activation publication before reentrant latency notification, main-thread queries during mutable DSP, synchronous notification re-entry, projected-value changes, reset, and 1,000 allocation/deallocation-free dynamic callbacks. The unstarted-activation notification regression failed before instance-owned debt replaced processor-local debt;
- default Stacked-Borrows Miri 0.1.0 (`16d1ffac17`, 2026-10-26) passed the full `host_tail` test and `exported_bypass::readonly_output_tables_preserve_host_ownership`. The latter checks original callback/table/context identity, success/failure propagation, safe local descriptor replacement, and actual inactive/active raw flush;
- rebuilt packaged conformance: 35 passed / 0 failed / 9 skipped; delayed probe: 21 passed / 0 failed / 23 skipped. Both five-second, two-worker fuzz runs passed with the unchanged pinned validator and reviewed generator correction.

Fuzzing exposed subnormal pass-through in bypass. The fixture now applies its normal subnormal cleanup to the unity-gain dry path; f32/f64 regression inputs and both originally failing seeds passed after correction. This is product policy, not a framework bypass algorithm.

The [Clack audit](../research/clack-pinned-adapter-audit.md) records the independently reviewed read-only descriptor, typed-event provenance, and shared tail-getter boundaries. The Clack revision is unchanged; common/plugin/extensions carry the documented local corrections. The Miri tail fixture owns raw audio tables rather than qualifying the pinned host's multiport builder. These are focused Miri results, not a whole-Clack or whole-workspace claim.

Hosted [Rust CI](https://github.com/nijaru/chassis/actions/runs/40990508543) and [CLAP Conformance](https://github.com/nijaru/chassis/actions/runs/40990508501) succeeded at this exact source revision. Every job passed, including all Linux/macOS/Windows workspace and packaged validator/fuzz jobs.

No production DAW scenario or representative performance benchmark was rerun. Note/event-port deployment, scheduling/activity hints, prepared resource adoption, and arbitrary product DSP remain outside this qualification.

### Global additive float modulation — 2026-10-24

At code revision `f7459c6aabc8961302b850e7ea5d96571cd87884` on macOS 26.6.2 arm64:

- 202 workspace tests passed; local stable Rust 1.99.1 and CI-baseline Rust 1.98.0 suites and final focused checks passed. Formatting, strict all-feature/all-target Clippy on both compilers, warning-denied rustdoc, local Markdown links, and release workspace build passed;
- `cargo deny check` 0.19.0 passed with unused-license-allowance warnings; `cargo machete` 0.9.1 found no unused dependencies. Hosted CI additionally passed its pinned tool versions;
- core tests cover explicit Float-only admission, finite unrestricted amounts, independent base ramps and modulation steps, equal-offset source order, effective clamping including finite overflow, held lifetime, state exclusion/load preservation, and mixed-batch failure atomicity;
- actual-entry tests cover global-only flags, audible f32/f64 mixed controls, inactive/active flush, reset/reactivation, unmodulated get/save values, fresh-instance reopening, strict raw targeting including `-2`, known invalid/non-finite/unsupported controls, malformed record sizes, and combined process-event overflow;
- resource-backed core/CLAP tests freeze consumed base and modulation through deferred restart, reset, loads/reversion, and active flush while retaining desired modulation for reactivation. A paused old block's accepted modulation survives a newer state load that rejects its base CAS;
- 1,000 f32 and 1,000 f64 callbacks for each of all-base and maximum-bound mixed controls measured zero allocations/deallocations and realtime host-log calls. The pending-resource probe also measured 1,000 mixed-control callbacks with reset, without allocation/deallocation, resource destruction, or retargeting;
- rebuilt packaged conformance: 35 passed / 0 failed / 9 skipped; delayed probe: 21 passed / 0 failed / 23 skipped. Both five-second, two-worker fuzz runs passed using the exact validator pin plus the reviewed correction described below. Its added generator regression failed the original code and passed the correction.

Deliberate regressions failed when conflating modulation with base points, consuming desired instead of frozen modulation, validating targeting before ignoring unknown IDs, or making held-signal retention depend on successful base completion. All mutations were restored. Independent review also identified Windows line-ending requirements for the new installer/patch; explicit LF attributes passed a `core.autocrlf=true` checkout probe and the actual hosted Windows job.

Hosted [Rust CI](https://github.com/nijaru/chassis/actions/runs/40119880419) and [CLAP Conformance](https://github.com/nijaru/chassis/actions/runs/40119880386) succeeded at this exact source revision, with every Linux/macOS/Windows job passing, including the corrected validator regression, packaged validation, and bounded fuzz. The user-installed validator and the audited Clack pin/local process patch remain unchanged.

No production DAW scenario, representative performance benchmark, or new Miri run was performed. CHSS bytes and raw sample-reference construction are unchanged. This qualifies global additive float modulation, not per-note/expression, other parameter domains, or arbitrary product DSP.

### Validator source and local fix

The qualification tool remains `clap-validator` 0.4.1 at `b2f1d9b79b1d264a5747f46707d72b1aa40a02ef`, with the reviewed [global-modulation patch](../../vendor/clap-validator/global-modulation.patch). The pin's [`ParamFuzzer::generate_event`](https://github.com/free-audio/clap-validator/blob/b2f1d9b79b1d264a5747f46707d72b1aa40a02ef/src/tests/rng.rs#L863-L891) constructs base-value events containing signed modulation amounts. For a `0..1` gain this sends invalid negative base values; strict plugin rejection correctly fails the unmodified `param-fuzz-modulation` test. Do not loosen parameter admission or exclude that test to compensate.

That patch changes only the global modulation branch's event variant, C struct/header, and amount field, plus a focused seeded regression that fails the original generator. It does not change assertions, ranges, test selection, or production code.

Native-note qualification exposed a second generator defect: tuning was sampled from `-128..=128` instead of CLAP's `-120..=120`, and volume admitted zero despite `0 < x <= 4`. The [native-note range patch](../../vendor/clap-validator/native-note-ranges.patch) corrects only these bounds and adds a fixed-seed 20,000-event domain regression. It fails the original code on tuning `127.85912075812644` and passes the correction. Strict plugin validation remains unchanged; no validator test is excluded or weakened.
MIDI 2-only ports exposed a third generator defect: the legacy generator can select a port supporting neither native notes nor MIDI 1 and exhaust its 1,024 retries on inapplicable parameter events. The [port-selection patch](../../vendor/clap-validator/midi2-port-selection.patch) selects only ports for which it can generate note traffic, retaining original host indices. Its seeded regression fails the previous generator's panic and covers MIDI 2-only and interleaved mixed configurations. This adds no UMP or SysEx generation; actual-entry tests must establish that fidelity separately. All three patches retain upstream MIT terms and the original license notice; the tool does not ship in plugin artifacts.

[The installer](../../.github/scripts/install-clap-validator.sh) fetches the exact workflow pin, requires all three patches to apply, runs all binary unit regressions on Rust 1.98.0, and installs into `target/clap-validator/bin` without replacing the user's CLI. All three platform jobs call that same executable for validation and fuzzing. Re-audit and remove each patch when a pinned upstream replacement corrects its generator; historical results above/below must be read with their recorded source delta.

### Parameter control policy — 2026-10-24

At code revision `9f17ac3` on macOS 26.6.2 arm64:

- 196 workspace tests passed with stable Rust 1.99.1 and CI-baseline Rust 1.98.0; formatting, strict all-feature/all-target Clippy on both compilers, warning-denied rustdoc, local Markdown links, and release workspace build passed;
- `cargo deny check` 0.19.0 passed with unused-license-allowance warnings; `cargo machete` 0.9.1 found no unused dependencies. Local tools differ from CI's pins;
- core tests cover nonlinear controls, author-owned units/precision, unchanged plain-unit state, extreme/subnormal/constant float domains, exact wide-integer step rounding, full-width integer text, invalid policy results, sticky writer errors, and configuration-based schema drift;
- actual-entry tests share the exported percent policy, preserve stepped plain conversion, accept disambiguated custom choice syntax, and reject truncated multibyte text, embedded NULs, or swallowed writer failures;
- existing 1,000 f32 and 1,000 f64 bounded-event callbacks still measured zero allocations/deallocations and realtime host-log calls with author control policy attached;
- rebuilt packaged conformance: 35 passed / 0 failed / 9 skipped; delayed probe: 21 passed / 0 failed / 23 skipped. Pinned `clap-validator` 0.4.1 passed both five-second, two-worker fuzz runs.

Regressions failed when restoring adapter whitespace trimming, bypassing text-buffer checks, ignoring policy configuration equality, or replacing subnormal-safe interpolation. Final review also exposed wide integer half ties reversed by converting the span to `f64`; the added regression failed before exact binary-coordinate rounding replaced that calculation. Independent review checked the bounded integer-product proof and boundary cases.

Hosted [Rust CI](https://github.com/nijaru/chassis/actions/runs/40068376120) and [CLAP Conformance](https://github.com/nijaru/chassis/actions/runs/40068376228) succeeded at `9f17ac3`, with every Linux/macOS/Windows job passing, including CI's pinned dependency tools and packaged validator/fuzz matrix.

No production DAW scenario, representative performance benchmark, or new Miri run was performed. CHSS bytes and raw sample-reference construction are unchanged. Framework normalized control policy does not imply a custom CLAP host-knob taper or a new editor integration.

### Complete CLAP custom-state projection — 2026-10-24

At code revision `75202f9` on macOS 26.6.2 arm64 with stable Rust 1.99.1:

- workspace tests: 189 passed; formatting, strict all-feature/all-target Clippy, warning-denied rustdoc, local Markdown links, and release workspace build passed;
- CI-baseline Rust 1.98.0 workspace tests and strict Clippy passed locally;
- `cargo deny check` 0.19.0 passed with unused-license-allowance warnings; `cargo machete` 0.9.1 found no unused dependencies. Local tools differ from CI's pins;
- actual-entry resource-backed state tests cover original custom defaults, component migration/validation, failure-atomic rejection, immediate restart notification, deferred processing, active flush, reset/repeated loads/reversion (including before callback observation), save/reopen, and resource preparation on reactivation;
- 1,000 pending resource-backed f32 callbacks with parameter input and reset measured zero allocations/deallocations, no retargeting or destruction of old DSP resources, and unchanged saveable desired state;
- a load during paused DSP saves the accepted complete replacement, defeats old endpoint publication, and retains the last old block's local parameter baseline until reactivation;
- production-helper tests cover custom-epoch gating, scalar-write epoch preservation, and complete-state rejection at terminal generation exhaustion; Loom models cover coherent scalar/epoch snapshots and existing bounded/CAS ordering;
- deployment admission tests preserve original defaults, reject incompatible retained policy/schema drift, and reject defaults outside the bounded wire budget;
- rebuilt/package-qualified conformance: 35 passed / 0 failed / 9 skipped; delayed probe: 21 passed / 0 failed / 23 skipped. Pinned `clap-validator` 0.4.1 (`b2f1d9b79b1d264a5747f46707d72b1aa40a02ef`) passed both five-second, two-worker fuzz runs.

Actual-entry regressions failed when bypassing the custom-epoch guard, forwarding withheld trajectories, or reacquiring a newer publication token after DSP. Design review exposed the contention case: an unreadable baseline also withholds automation for that block, without permanently latching the resource gate. Custom ownership and reclamation remain off-callback; this does not qualify prepared resource adoption or background tasks.

Hosted [Rust CI](https://github.com/nijaru/chassis/actions/runs/40064059445) and [CLAP Conformance](https://github.com/nijaru/chassis/actions/runs/40064059500) succeeded at `75202f9`, with every Linux/macOS/Windows job passing, including CI's pinned dependency tools and packaged validator/fuzz matrix.

No production DAW scenario, representative performance benchmark, or new Miri run was performed. Raw sample-reference construction and CHSS bytes are unchanged; arbitrary boxed errors and DSP panics remain outside realtime qualification.

### Component-owned complete state — 2026-10-23

At code revision `7620284` on macOS 26.6.2 arm64 with stable Rust 1.99.1:

- workspace tests: 185 passed; formatting, strict all-feature/all-target Clippy, warning-denied rustdoc, and release workspace build passed;
- CI-baseline Rust 1.98.0 workspace tests and strict Clippy passed locally;
- `cargo deny check` 0.19.0 passed with unused-license-allowance warnings; `cargo machete` 0.9.1 found no unused dependencies. Local tool versions differ from CI's pins;
- resource-backed core state proof covers validated defaults without persistence identity, complete replacement/rejection, component migration, schema admission, desired-state save/reopen, deferred-reactivation processing with coupled table addressing, reset/reversion, and deterministic reactivation;
- 1,000 pending resource-backed callbacks with float ramp/choice input and reset measured zero allocations/deallocations, retained the saveable desired generation, and did not retarget old resources;
- actual-entry CLAP state tests cover scalar component migration/validation, atomic rejection, schema drift, and custom defaults differing between temporary factory and retained main-thread definitions;
- packaged conformance: 35 passed / 0 failed / 9 skipped; delayed probe: 21 passed / 0 failed / 23 skipped. Pinned `clap-validator` 0.4.1 (`b2f1d9b79b1d264a5747f46707d72b1aa40a02ef`) passed both five-second, two-worker fuzz runs.

The coupled-resource regression failed when restoring either pre-fix parameter selection or trajectory forwarding. Independent review found the retained-definition custom-default and load-schema admission holes; actual-entry regressions failed when those checks were removed, and both are now enforced by one scalar admission helper. The previous semantic-state fixture was replaced with this resource-backed proof; typed invalid-value/migration-output protection remains in the codec tests, while the new fixture exercises component-owned policy rather than per-load test closures.

Hosted [Rust CI](https://github.com/nijaru/chassis/actions/runs/40030698060) and [CLAP Conformance](https://github.com/nijaru/chassis/actions/runs/40030698084) succeeded at `7620284`, with all Linux/macOS/Windows jobs passing. This includes CI's pinned dependency tools and packaged validator/fuzz matrix.

At this baseline, custom-state deployment remained unsupported. The core transition intentionally discards parameter automation until reactivation; this baseline did not qualify arbitrary product DSP or the later complete-state bridge. No production DAW, representative performance benchmark, or new Miri run was performed; raw reference construction and CHSS bytes are unchanged.

### Realtime rejection and dense projection — 2026-10-23

At code revision `d6e7eff` on macOS 26.6.2 arm64 with stable Rust 1.99.1:

- workspace tests: 182 passed, including dense base-value coherence through control/state/reset/automation, invalid dense-value rejection, stable-ID persistence after choice reordering, and existing lifecycle/panic/concurrency cases;
- formatting, strict all-feature/all-target Clippy, release workspace build, and warning-denied rustdoc: passed;
- CI-baseline Rust 1.98.0 workspace tests and strict Clippy: passed locally;
- `cargo deny check` 0.19.0: passed with unused-license-allowance warnings; `cargo machete` 0.9.1: no unused dependencies. Local tooling differs from CI's pins;
- core allocation instrumentation now also measures dense base-value synchronization and invalid dense-choice rejection over 1,000 callbacks, including after a decoded stable-ID state load, with zero allocations/deallocations;
- actual-entry accepted f32/f64 callbacks and rejected partial-alias callbacks measure zero allocations/deallocations; the host-log-enabled harness observes no realtime log calls. A no-host-log rejection probe also passed while qualifying the local plugin patch;
- packaged conformance: 35 passed / 0 failed / 9 skipped; delayed probe: 21 passed / 0 failed / 23 skipped;
- installed pinned `clap-validator` 0.4.1, revision `b2f1d9b79b1d264a5747f46707d72b1aa40a02ef`: both five-second, two-worker fuzz runs passed.

The actual-entry rejection allocation assertion failed before the fix with one allocation. Independent source reviews found no blocking issue in the narrow vendored plugin delta or dense projection changes. Cargo resolves one patched plugin crate for Chassis, extensions, and the test host. The [Clack audit](../research/clack-pinned-adapter-audit.md) owns source provenance, the reporting delta, and why registry 0.2.0 does not replace it.

Arbitrary boxed errors and DSP panics remain outside realtime qualification. No production DAW scenario, representative performance benchmark, or new Miri run was performed; sample-reference construction is unchanged. Hosted [Rust CI](https://github.com/nijaru/chassis/actions/runs/40022067596) and [CLAP Conformance](https://github.com/nijaru/chassis/actions/runs/40022067685) both succeeded at `d6e7eff` on 2026-10-23. All Linux/macOS/Windows jobs passed, including CI's pinned dependency tools and packaged validator/fuzz matrix.

### Boundary redesign qualification — 2026-10-13

At code revision `b0dce56` on macOS arm64 with stable Rust 1.99.0:

- workspace tests: 181 passed, including whole callback topology, dense-choice atomic rejection/canonical persistence, active custom-state restart/reversion, typed/migrated invalid-state rejection, stepped CLAP conversion, output masks, and exported delay reset;
- formatting, strict all-feature/all-target Clippy, release workspace build, and warning-denied rustdoc: passed;
- `cargo deny check` 0.19.0: passed with unused-license-allowance warnings; `cargo machete` 0.9.1: no unused dependencies. Local tooling differs from CI's pins;
- three focused `raw_audio::tests` passed Miri under default Stacked Borrows and `-Zmiri-tree-borrows`, using nightly 1.101.0 (`080cc2714`, 2026-10-11); a fresh independent source review found no new code-safety blocker;
- accepted actual-entry callbacks, including legal exact-in-place audio, remain allocation/deallocation-free in the measured configurations;
- packaged conformance: 35 passed / 0 failed / 9 skipped; delayed probe: 21 passed / 0 failed / 23 skipped;
- installed pinned `clap-validator` 0.4.1, revision `b2f1d9b79b1d264a5747f46707d72b1aa40a02ef`: both five-second, two-worker fuzz runs passed.

Whole-topology and policy-order regression tests failed at original revision `c936496`; state/adapter regressions also failed before their fixes. The schema-immutability doctest now supplies a valid component definition, with a positive compile probe confirming that forbidden schema replacement is its failure reason. Obsolete callback choice-text validation was removed: dense choice indices now carry that contract, while stable IDs remain validated at setup/persistence boundaries.

**Gap at this baseline (closed by the later local plugin patch):** upstream Clack's process-error reporter allocates/formats for host logging or writes stderr. A temporary warmed actual-entry rejection probe observed one allocation before returning. Valid-callback evidence does not qualify rejected callbacks or arbitrary DSP panics; see the [source audit](../research/clack-pinned-adapter-audit.md). Host pointer provenance/extent, initialization, metadata separation, and concurrency remain obligations.

Local CI-baseline Rust 1.98.0 workspace tests and strict Clippy also passed at test revision `37429d1`, after replacing new float equality assertions with bit-exact checks. Production code is unchanged from `b0dce56`.

Hosted [Rust CI](https://github.com/nijaru/chassis/actions/runs/38460788170) and [CLAP Conformance](https://github.com/nijaru/chassis/actions/runs/38460787972) both succeeded at `37429d1` on 2026-10-13. All Linux/macOS/Windows jobs passed, including CI's pinned dependency tools and packaged validator/fuzz matrix.

No production DAW scenario or representative performance benchmark was rerun. The previous safe-pair benchmark does not measure the new O(C²) raw alias boundary.

### Refresh validation — 2026-10-11

At code revision `e5be210` on macOS arm64 with stable Rust 1.99.0:

- workspace tests: 168 passed, including direct-runtime automation carryover/state/reactivation, invalid-batch atomicity, generation-cache/terminal rejection, and existing Loom/allocation/host cases;
- the core allocation probe now exercises float/integer/boolean/choice completion over 1,000 callbacks, including replacement after a separately allocated control choice and a decoded state load, with zero callback-thread allocations/deallocations;
- formatting, strict all-feature/all-target Clippy, release workspace build, and warning-denied rustdoc: passed;
- CI-baseline Rust 1.98.0 workspace tests and strict Clippy: passed locally;
- `cargo deny check` 0.19.0: passed with unused-license-allowance warnings; `cargo machete` 0.9.1: no unused dependencies. These local versions differ from CI's pinned tools;
- packaged conformance: 35 passed / 0 failed / 9 skipped; delayed probe: 21 passed / 0 failed / 23 skipped;
- installed `clap-validator` 0.4.1 from pinned revision `b2f1d9b79b1d264a5747f46707d72b1aa40a02ef` (verified in Cargo's install metadata): both five-second, two-worker fuzz runs passed.

The direct-runtime carryover test failed before runtime endpoint retention. While implementing retention, the allocation probe caught one last-owner choice deallocation; canonicalizing control/state values to schema-owned IDs fixed it. Earlier custom-field-loss and lossy-integer regressions remain protected. Duplicate serial interleaving models were removed: their writer-serialization/coherent-snapshot protection remains in the stronger Loom weak-memory cases, alongside actual production-helper tests. Callback allocation/work evidence remains the tested configurations, not every possible client. No REAPER scenario or representative performance benchmark was rerun.

Hosted [Rust CI](https://github.com/nijaru/chassis/actions/runs/38122940824) and [CLAP Conformance](https://github.com/nijaru/chassis/actions/runs/38122940822) both succeeded at `e5be210` on 2026-10-11, with all Linux/macOS/Windows jobs successful, including CI's pinned dependency tools and packaged validator/fuzz matrix. Earlier successful runs at `05062c2` and `5bb628f` remain historical evidence.

### Local validation — 2026-09-07

At code revision `bd0a153` on macOS arm64 with Rust 1.98.1:

- workspace tests: 119 passed, including Loom, allocation probes, active-load/automation concurrency, and the schema-replacement compile-fail check;
- formatting, strict all-feature/all-target Clippy, and release workspace build: passed;
- `cargo deny check`: passed (unused license allowances reported as warnings); `cargo machete`: no unused dependencies;
- packaged conformance artifact: 35 passed / 0 failed / 9 skipped;
- packaged delayed probe: 21 passed / 0 failed / 23 skipped;
- pinned `clap-validator` 0.4.1: both five-second, two-worker fuzz runs passed.

The REAPER and performance baselines below were not rerun for this revision.

## Current in-process CLAP evidence

Tests under `crates/chassis-clap/tests/` exercise the actual exported Chassis CLAP entry through pinned Clack host APIs. Narrow raw-descriptor regressions supplement those actual-entry checks at unsafe boundaries.

Current cases include:

- `host_conformance.rs`: f32/f64 callback dispatch, stereo main + stereo sidechain, configured 64-event base/mixed-control bounds, held global modulation and state exclusion, strict targeted/malformed-control rejection, accepted/rejected-callback allocation/deallocation counting and absence of realtime host logging, author-defined percent display/parsing and stepped conversion through display/flush/process, output constant masks, legal raw in-place audio, illegal partial-alias rejection, reactivation, latency callbacks, audio-thread transfer, repeated inactive instances;
- `host_control_text.rs`: custom choice syntax/stable identity, multibyte buffer boundaries, embedded NUL rejection, and formatter errors swallowed by author code;
- `exported_probe_reset.rs`: actual exported delay fixture reset clears history/positions without allocation and retains the activation delay;
- `host_frame_bounds.rs`: activation frame extremes and over-bound rejection;
- `host_activation_failure.rs`: product activation failure and same-instance retry, explicit descriptor feature preservation, and rejection of unsupported event-port schemas;
- `host_latency_audio.rs`: nonzero reported latency matching actual delayed audio;
- `host_restart.rs`: one processor restart request per activation, immediate successful-state-load restart notification before processing, rejected state without restart, unchanged active latency, and reactivation using published state;
- `host_active_state_save.rs`: coherent CLAP state save while processing is active;
- `host_state_policy.rs`: component-owned scalar migrations/validation, atomic load rejection, one main-thread definition through init/load/reactivation, and deployment wire-budget rejection;
- `stream_descriptor.rs`: read-only input/output stream tables, original descriptor/context forwarding, partial transfers, EOF/errors, absent callbacks, safe wrapper replacement and preserved original callbacks;
- `host_custom_state.rs`: resource-backed complete state through default save, migration/rejection, deferred restart/reset/reversion, active flush, save/reopen, zero-allocation pending callbacks, and a load racing old DSP completion whose accepted modulation survives rejected base completion;
- `host_reentrancy.rs`: plugin -> host -> plugin main-thread re-entry through parameter-rescan and latency-change callbacks;
- `host_panic_containment.rs`: factory/activation-metadata panic containment with preserved controls, byte-identical desired state, exact processor destruction and same-instance retry; reset-failure latching in both precision wrappers; process panic containment and teardown.
- `exported_notes.rs`: native port metadata, f32/f64 mixed input order, onset expressions, exact raw wildcard admission, zero-velocity on, original input-port voice feedback including cross-block debt, host output rejection, and callback allocation/deallocation.
- `exported_midi.rs`: zero-audio MIDI 1/SysEx and four-word MIDI 2/UMP, per-port dialects, independent routes, exact contents/offsets/flags, payload ownership, mixed controls, whole-batch malformed admission, essential output rejection, and allocation-free maximum/overflow bounds.

The full adapter allocation test covers 1,000 f32 and 1,000 f64 callbacks for each of all-base and mixed base/modulation streams, with stereo main + stereo sidechain and exactly the configured 64 parameter controls, plus actual-entry exact-in-place acceptance and partial-alias rejection, with zero measured allocation/deallocation or host-log calls on the callback thread.

## Fixed-resource subset boundary

M1's current proof combines the fixtures below; it does not require each fixture to implement every capability. The dated checks above own revision/platform qualification. [The roadmap](../roadmap.md#usable-milestones-within-phase-1) carries authoring/cost checks forward into M2–M4.

| Boundary | Qualified behavior and limits | Proof entrypoints |
| --- | --- | --- |
| State/control | Independent parameter domains, custom-state transactions, save/reopen, frozen resource epochs, held external modulation, fixed CLAP save admission and read-only stream-descriptor ownership | `semantic_state.rs`, `host_state_policy.rs`, `host_custom_state.rs`, `stream_descriptor.rs` |
| Lifecycle/failure | Failed activation publishes no child/metadata; contained reset failure disables the activation; failed processing completes no base/modulation/tail endpoints. Already-written audio/history/output is not transactional; abandon damaged DSP | `lifecycle_negative.rs`, `host_panic_containment.rs`, `native_notes.rs`, `tail_bypass.rs` |
| Frames/layouts/buffers | Activation-selected frame and topology bounds, dense endpoint legality, separate/in-place access, accepted exact aliases and rejected partial aliases at the raw boundary | `host_frame_bounds.rs`, `audio_endpoint_runtime.rs`, `layout_sidechain_runtime.rs`, `host_conformance.rs` |
| Events/controls | Declared global controls, native note/expression addressing, opaque MIDI/SysEx/UMP, source-defined mixed order, explicit essential-output rejection retaining prior output. Per-note parameter modulation remains unsupported | `host_conformance.rs`, `exported_notes.rs`, `exported_midi.rs`, `native_notes.rs` |
| Capacity/observations | Independent event/count/byte attempt limits; rejected SysEx charges byte capacity. Telemetry rejects busy/exhausted publication without writes and bounds contended reads; only accepted snapshots replace display state | `exported_midi.rs`, `native_notes.rs`, `telemetry.rs` unit tests, `telemetry_alloc.rs` |
| Public authoring/composition | Effects, instruments, event-only processors and direct embedding. Linked stereo/real-sidechain processing composes two instances through caller-owned audio with timed typed controls and zero measured heap traffic; that workload is separate-buffer `f64`, not a new graph or CLAP fixture | `instrument_runtime.rs`, `exported_notes.rs`, `exported_midi.rs`, `realtime_alloc.rs` and its `support/linked_composition.rs` workload |
| Execution costs | Equivalent useful DSP through bare ordinary slices, direct runtime and actual CLAP; three consumed base/modulation trajectories, event-density and focused topology/exact-alias comparisons. Shared frame-major evaluation avoids repeated channel cursor work. Local batch-average measurements, not callback-tail or arbitrary-scale guarantees | `benches/adapter_overhead.rs`, `tests/benchmark_workloads.rs`; [conditions and results](#realtime-allocation-and-performance) |

This boundary does not qualify portable source-domain ramps/anchors, gestures/control origins, compatible prepared-resource adoption, a DAW, or representative callback-tail latency. M2/M3 and the broader M4 host/compatibility gates remain separate.

## Core conformance

The format-independent proof is split by concern while exercising the same public runtime model:

- `crates/chassis-runtime/tests/conformance.rs`: schema rejection, lifecycle, buffer relationships, process bounds/context, base parameters, sample-accurate automation, invalid events, generic non-flat buffer-source traversal, and rejection of structurally valid but unsupported audio configurations;
- `crates/chassis-runtime/tests/automation_runtime.rs`: final typed endpoints retained after successful DSP, equal-offset last-value order, event-free carryover, block-local ramp continuation, canonical encoded state, subsequent control precedence, reactivation, and invalid-batch failure atomicity;
- `crates/chassis-runtime/tests/modulation.rs`: Float-only explicit opt-in, finite unrestricted amount admission, and clamped finite-overflow composition; `automation_runtime.rs` also covers interleaved base ramps, held lifecycle/state exclusion, and failed mixed-batch atomicity; `semantic_state.rs` covers frozen consumed modulation with desired amounts retained for reactivation;
- `crates/chassis-runtime/tests/parameter_control.rs`: nonlinear mapping, units/precision, extreme and constant numeric domains, distinct discrete/text rounding, wide-integer rounding, full-width integer text, invalid policy outputs, writer failures, and policy-configuration schema drift;
- `crates/chassis-runtime/tests/component_schema_runtime.rs`: one coherent schema snapshot, dense lookup, and rejection of another definition binding;
- `crates/chassis-runtime/tests/audio_endpoint_runtime.rs`: active/inactive port, direction, channel-range, and dense endpoint legality before product DSP;
- `crates/chassis-runtime/tests/event_schema_runtime.rs` and `note_runtime.rs`: event-schema authority, dense note-port addressing, wildcard handling, and zero-audio note processing;
- `crates/chassis-runtime/tests/instrument_runtime.rs`: event-driven instrument with no audio input, output-only stereo process buffers, and sample-positioned note on/off behavior;
- `crates/chassis-runtime/tests/multi_output_runtime.rs`: multiple semantically distinct output buses routed by dense `AudioPortIndex` even when callback buffers arrive in a different order;
- `crates/chassis-runtime/tests/layout_sidechain_runtime.rs`: one immutable schema reactivated across accepted mono and stereo+sidechain configurations, activation-derived resources, and policy rejection of a structurally valid unsupported combination;
- `crates/chassis-runtime/tests/dynamic_metadata_runtime.rs`: audio/event keys, names, and capabilities created from runtime-owned metadata, then resolved to dense callback identities without strings in the process path;
- `crates/chassis-runtime/tests/semantic_state.rs`: schema-owned complete semantic state, custom-state validation, transactional publication, and migration;
- `crates/chassis-runtime/tests/state_adversarial.rs`: bounded hostile/truncated input, resource limits, failure atomicity, and current schema-owned complete-state loading;
- `crates/chassis-runtime/tests/lifecycle_negative.rs`: product activation failure, state preservation, inactive post-failure state, successful reuse;
- `crates/chassis-runtime/tests/realtime_alloc.rs`: repeated typed automation completion with callback-thread allocation/deallocation counting, including choice replacement after control edits and decoded state loading; its `support/linked_composition.rs` workload adds real sidechain-driven linked stereo processing, timed typed controls, independently checked composed output, state isolation and off-callback teardown;
- `crates/chassis-runtime/tests/latency.rs`: activation-scoped latency snapshot/stability/removal/recomputation;
- `crates/chassis-runtime/tests/native_notes.rs` and `tail_bypass.rs`: failure-atomic base/modulation/tail completion, including DSP/tail panics after output/history mutation, output attempt bounds and abandoning damaged processors;
- `crates/chassis-runtime/src/telemetry.rs` unit tests and `tests/telemetry_runtime.rs` / `telemetry_alloc.rs`: coherent accepted snapshots, deterministic busy/exhausted/contended outcomes, last-accepted display policy, processor-independent observation lifetime, and callback allocation/deallocation.

Together these fixtures now exercise conventional effects, event-only processors, instruments, multi-output processors, multiple legal layouts/sidechains, dynamic/hosted schema metadata, direct non-plugin runtime use, and CLAP deployment through the same component/runtime ownership model. None required a second lifecycle, richer I/O-policy language, or mandatory helper family.

Grow these public-contract tests as semantics are added; do not create a second conceptual runtime for adapters.

## Component-schema / runtime migration checkpoint — 2026-09-12

The following pre-alpha architecture changes were gated with workspace formatting, full tests, and strict all-target/all-feature Clippy before their semantic commits landed:

- audio stable keys/names migrated to borrowed-or-owned setup metadata while callback endpoints remained dense-only;
- event stable keys/names/dialect lists migrated to borrowed-or-owned setup metadata while note/event callback addressing remained dense-only;
- schema-owned `AudioIoPolicy` added with policy-definition validation, policy drift checks, runtime activation enforcement, and CLAP setup enforcement;
- conventional effect policy restricted to stereo main I/O with optional stereo sidechain rather than silently accepting arbitrary layouts;
- runtime complete-state APIs consolidated on schema-owned identity, deleting runtime explicit-product-ID and parameter-only compatibility surfaces;
- heterogeneous instrument, multi-output, layout/sidechain, and dynamic-metadata fixtures added.

The resulting `ComponentSchema` / `InstanceRuntime` ownership shape is considered a candidate-stable architecture, not a published compatibility promise. Later graph/device/host/deployment clients may still reveal concrete semantic gaps.

## Active state-save evidence

[Parameters/state](parameters-state.md#complete-clap-state-publication) owns the complete-generation save/publication contract, including resource-epoch gating and in-flight DSP completion. Evidence exists at three levels:

1. direct publication unit tests;
2. Loom atomic models;
3. actual-entry CLAP host tests that pause DSP before endpoint publication: scalar save sees both old or both new endpoints, and a complete custom-state load saves its accepted replacement without contamination by old DSP completion.

The [REAPER smoke](#reaper-786-smoke--2026-11-30) saves a real project during playback and checks its saved state and reopened audio. It complements the in-process publication interleavings; it does not force a save at a specific point in a callback.

## Realtime allocation and performance

Current mechanical evidence:

- core `InstanceRuntime::process`: zero measured post-activation callback-thread allocation/deallocation;
- full CLAP adapter: zero measured allocation/deallocation under the representative mapped topology/event-bound test;
- frame-count minimum/maximum callbacks succeed and over-bound processing is rejected.

The manual [useful-DSP benchmark](../../crates/chassis-clap/benches/adapter_overhead.rs) shares its [workload](../../crates/chassis-clap/benches/support/workload.rs) with [committed equivalence tests](../../crates/chassis-clap/tests/benchmark_workloads.rs):

```sh
cargo bench -p chassis-clap --bench adapter_overhead --locked -- --verify-only
cargo bench -p chassis-clap --bench adapter_overhead --locked
```

It compares bare trusted kernels, direct runtime and actual CLAP process calls, each with shared frame-major control evaluation or independent per-channel cursor bundles. Useful DSP applies gain, wet/dry and linked ducking with three globally modulated floats. Bare kernels evaluate and retain the same stepped controls inside timing but omit framework admission/publication services; they are not a pre-expanded-curve floor. Every path includes identical main-input refill and rendered-output consumption. Setup and independent audio/state equivalence checks are outside timing.

The primary matrix is stereo main plus stereo sidechain, separate buffers, 32/128/512 frames, `f32`/`f64`, and 0/12/64 combined base/modulation events. Focused 128-frame, zero/bound-event cases add mono, mono sidechain, no sidechain, eight discrete main channels and exact reciprocal in-place pairs. Without a sidechain, the detector uses linked main input. Different detector/topology cases are not isolated adapter-only comparisons. Invalid raw aliases remain rejection tests, not useful-DSP timing workloads.

**Measurement — 2026-11-12, source `8c683fe87b06d0d6e19e0e69c06dbd07e502e1ca`:** Mac15,9 / Apple M3 Max / arm64, 16 logical CPUs, macOS 26.7.2 (25G332), rustc 1.99.1 (58cf8f9c3 2026-10-13), LLVM 23.1.1, `opt-level=3`, thin LTO, 16 codegen units and incremental compilation (inherited host Cargo configuration), no custom Rust flags, 48 kHz, AC power. This was an interactive desktop with background activity, not isolated or frequency-pinned hardware. Shared CI VM timing is not production performance evidence.

Each of two serial full runs produced 228 rows. Each row reports p50/p95/p99 of **24 batch-average callback times**, after 64 warmup callbacks. Iterations per batch are `(262144 / (main_channels * frames)).clamp(64, 2048)`; six path/strategy combinations rotate through every order position four times. With 24 batches, nearest-rank p99 is the maximum batch average, **not individual callback-tail latency**. Across the 228 cells, absolute cross-run p50 differences had median 0.48%, p95 4.12% and maximum 8.94%; these describe repeat variation, not callback percentiles.

Representative 128-frame stereo + stereo-sidechain results, in **µs/callback**. Ranges span both precisions and both runs' batch-average p50s:

| Events | Evaluation | Bare trusted | Direct runtime | CLAP |
| --- | --- | --- | --- | --- |
| 0 | Shared | 0.426–0.428 | 1.511–1.612 | 1.592–1.699 |
| 0 | Independent | 0.544–0.584 | 2.728–2.843 | 2.811–2.942 |
| 12 | Shared | 0.475–0.482 | 2.178–2.190 | 2.383–2.411 |
| 12 | Independent | 0.627–0.653 | 3.995–4.013 | 4.211–4.222 |
| 64 | Shared | 0.553–0.580 | 2.510–2.596 | 3.197–3.309 |
| 64 | Independent | 0.782–0.821 | 4.809–5.030 | 5.498–5.734 |

At 64 events with shared evaluation, the focused 128-frame CLAP p50 ranges were 3.026–3.126 µs for mono + mono sidechain, 3.194–3.238 µs for stereo + mono sidechain, 3.239–3.280 µs without a sidechain, 3.149–3.228 µs for stereo exact in-place, and 3.713–3.773 µs for eight discrete main channels + stereo sidechain. The primary 32- and 512-frame shared CLAP cases spanned 0.535–1.688 µs and 5.828–9.930 µs respectively across event loads, precisions and both runs.

The actionable result is to share effective controls when linked channels use the same trajectories. At 128 frames/64 events, this reduced full `f32` CLAP time by about 1.7× for stereo and 5.3× for eight channels versus independent bundles. Cloning a cursor does not share its mixed-event scan or value evaluation. Independent traversals still need independent cursors; these measurements do not select a universal DSP traversal order or justify a new indexing/span API.

CLAP-minus-runtime time includes raw pointer/alias mapping, event normalization and publication, not an isolated alias-classifier cost. Classification remains bounded O(writable channels × descriptors), quadratic for growing matched I/O; the eight-channel case is not an arbitrary-scale guarantee. These local results establish neither cross-framework superiority, a callback deadline, denormal performance, nor production-host behavior.

### Callback costs at `7a9474e`

**The validator ratio is not a callback ratio.** On the Intel machine, the delay probe triggered warnings on every run even though its callback took about the same time with either input. The trim effect had a separate, reproducible cost multiplying subnormal samples. Neither Mac fixture reproduced a twofold slowdown in isolation.

Release packages built with Rust 1.98.0 / LLVM 22.1.8, thin LTO, 16 codegen units, no custom Rust flags or floating-point mode changes. Serial runs without competing builds on Mac15,9 (M3 Max, macOS 26.7.3 25G342, AC, no REAPER) and i9-13900KF (Fedora 44, Linux 7.3.8 x86-64, `taskset -c 2`). No VM or Windows timing comparison.

The [pinned test](https://github.com/free-audio/clap-validator/blob/b2f1d9b79b1d264a5747f46707d72b1aa40a02ef/src/tests/plugin_instance/processing.rs#L135-L240) times ordinary input first, then tiny input. Each interval includes audio-thread setup, activation, random input generation, 50 process calls and buffer checks. It warns above 2×. Ran `validate -t '^process-audio-denormals$' --json` with the repository patches in 50 fresh invocations per package and machine. The first result column counts warnings and gives reported ratios; the remaining columns isolate the packaged CLAP process call in **µs per stereo block**.

| Machine / fixture | Validator | Ordinary | Subnormal | Silence | Paired subnormal / ordinary |
| --- | --- | ---: | ---: | ---: | ---: |
| M3 Max / trim | 0/50 | 4.76–4.89 | 4.74–4.90 | 4.78–4.92 | 0.99–1.01× |
| M3 Max / delay | 0/50 | 1.03–1.09 | 1.30–1.35 | 1.04–1.10 | 1.21–1.29× |
| i9 / trim | 50/50, 6.91–7.62× | 4.99–5.28 | 32.60–32.61 | 5.13–5.22 | 6.18–6.55× |
| i9 / delay | 50/50, 6.32–7.34× | 1.77–1.78 | 1.74–1.75 | 1.77 | 0.98–0.99× |

For isolation, a disposable build of the same validator timed only the call in `PluginAudioThread::process` with `Instant`. One activation per run, 44.1 kHz, 512 frames, separate f32 buffers, no events. Rotate three fixed blocks: signed white noise, signed nonzero subnormals with even mantissas, and silence. Check output bits against half gain or a 64-frame delay with subnormal cleanup, excluding the delay's first 64 carry-in samples per switch. After one warm-up rotation, collect 24 rotations, discarding two settling calls before each 128-call mean. Ranges span four runs' medians of those means and of within-rotation ratios, alternating fixture order. These are not individual callback tails.

Separately timing the validator's random fills before copying the fixed inputs gave **1.69–1.70 µs ordinary versus 48.56–48.60 µs tiny** on the i9, roughly 1.7–1.8 µs for either on the Mac. This explains why a delay that only swaps and cleans samples can warn on Linux. It does not identify the cause of individual hosted or concurrent Mac warnings. The external package shares the trim implementation but was not timed separately.

**Rejected experiment.** The [trim fixture](../../examples/clap-conformance/dsp/src/lib.rs) multiplies before flushing. With gain bounded to [0, 1], a disposable f32 variant handled subnormal inputs in integer mantissa units, using f64 to distinguish products rounding to signed zero from those flushed to positive zero. Signed boundary checks passed on both machines. In six alternating before/after pairs, i9 subnormal medians fell from 32.59–32.66 to 5.98–6.32 µs, but ordinary input rose from 4.99–5.42 to 5.94–6.38 µs. Mac ordinary input also rose (4.79–4.97 to 5.07–5.95 µs). The i9 validator still warned 20/20 times with the variant. Keep the simpler DSP; do not pay this cost on ordinary audio or change host floating-point policy. Products with sustained subnormal data need their own measurements.

**Useful DSP and controls.** Rebuilt the unchanged benchmark above at `9343dc2` and `7a9474e` on the same Mac, old/new/new/old. All 228 equivalence checks passed in each run. Comparing each case's two-run mean batch p50, median changes were −0.32% bare, −0.60% runtime and −1.05% CLAP. Absolute repeat differences relative to the first run (median/p95) were 1.93%/4.39% old and 1.41%/3.35% new. No broad regression or speedup is established.

128-frame stereo with stereo sidechain, separate buffers, **µs per callback**, old → new, averaging both precisions and runs:

| Events | Shared runtime | Shared CLAP | Independent runtime | Independent CLAP |
| --- | ---: | ---: | ---: | ---: |
| 0 | 1.469 → 1.463 | 1.566 → 1.551 | 2.733 → 2.694 | 2.825 → 2.794 |
| 12 | 1.584 → 1.582 | 1.844 → 1.831 | 2.866 → 2.869 | 3.150 → 3.125 |
| 64 | 1.894 → 1.904 | 2.703 → 2.697 | 3.180 → 3.171 | 4.090 → 3.944 |

This matrix measures the three-control workload, not an isolated speedup from the sample-map helper or a hard realtime deadline.

### M4 matched performance check — 2026-11-30

Rebuilt `8c683fe8` and `1ceb927` with the same Rust 1.98.0 (LLVM 22.1.8), thin LTO, 16 codegen units, incremental compilation off, and no custom Rust flags. Mac15,9 / M3 Max, macOS 26.7.3 (25G342), AC power, no REAPER or concurrent builds during timing. The benchmark and equivalence tests are unchanged between revisions; all 228 path/workload checks passed on both. Four serial runs used the order old, current, current, old. Absolute cross-run p50 differences had medians of 1.46% (old) and 1.79% (current), and p95s of 11.35% and 5.36%. These are repeat differences, not callback-tail measurements.

128-frame stereo + stereo-sidechain results, **µs/callback**. Each range spans the two precisions and two runs' batch-average p50s:

| Events | Evaluation | Direct runtime: old → current | CLAP: old → current |
| --- | --- | --- | --- |
| 0 | Shared | 1.495–1.618 → 2.634–2.865 | 1.595–1.656 → 2.734–2.964 |
| 0 | Independent | 2.688–2.775 → 5.065–5.478 | 2.757–2.848 → 5.157–5.579 |
| 12 | Shared | 2.142–2.246 → 2.898–3.086 | 2.370–2.418 → 3.163–3.354 |
| 12 | Independent | 3.838–3.985 → 5.424–5.886 | 4.068–4.199 → 5.695–6.113 |
| 64 | Shared | 2.461–2.687 → 3.199–3.316 | 3.214–3.357 → 3.955–4.148 |
| 64 | Independent | 4.638–4.902 → 6.059–6.392 | 5.292–5.611 → 6.833–7.228 |

Across matched cases, the median ratio of current to old mean p50 was **0.98× bare DSP, 1.42× direct runtime, and 1.37× CLAP**. At 128 frames and 64 events, sharing controls reduced current f32 CLAP time by 43% on stereo and 81% on eight main channels. Current stereo shared CLAP with 64 events took 2.000–2.071 µs at 32 frames and 12.566–13.280 µs at 512 frames.

Single runs on the same compiler narrowed the change to `ddea6d9` (timed normalized trajectories). At 128 frames, stereo f32, no events, direct-runtime p50 went from **1.475 / 2.611 µs** (shared / independent, scalar-provenance revision `5f8febd`) to **2.684 / 5.143 µs**. The benchmark only uses plain events and modulation, so paying this cost does not require a normalized event. Profile the common cursor path before changing the adapter, the alias classifier or the author-facing API; the revision comparison does not identify the responsible function.

### Constant-span cursor evaluation — 2026-11-30

A separate six-second macOS sample of the `e39e1d7` benchmark put `FloatParameterCursor::value_at` at the top of the leaf-frame counts. Inlining the existing body did not materially help. An event-free-only shortcut recovered idle cost but left some dense stepped cases slower. The shipped cursor instead remembers the exclusive end of a constant interval after finding the next relevant step or exhausting the stream. Held queries still validate offsets; ramps still interpolate and map as before. No new API, allocation, or event index is needed. The cursor grew from 80 to 88 bytes on arm64.

Compared `e39e1d7` with `6571462c64b935f417627c85d68af0a657b5b642` on the same machine, compiler, and profile as the matched M4 check. Both builds passed all 228 preflights. The run order was old, new, new, old. Across matched paths the median p50 ratio was **0.983× bare DSP, 0.515× direct runtime, 0.540× CLAP**. Repeat differences had median/p95 of 1.70%/10.74% before and 0.24%/1.66% after. Representative 128-frame stereo + stereo-sidechain shared results, in **µs/callback** across both precisions and runs:

| Events | Direct runtime: old → new | CLAP: old → new |
| --- | --- | --- |
| 0 | 2.772–3.187 → 1.486–1.500 | 2.889–3.295 → 1.635–1.647 |
| 12 | 3.063–3.411 → 1.606–1.621 | 3.359–3.706 → 1.907–1.928 |
| 64 | 3.372–3.689 → 1.929–1.943 | 4.208–4.593 → 2.791–2.795 |

A separate cursor-only probe verified every value against a 128-frame reference. Median batch-average cost per query was 4.22–4.28 ns before and 4.24 ns after for a plain linear ramp, and 10.53–11.22 ns before and 9.50–11.43 ns after for a normalized ramp with square mapping. It did not establish a ramp speedup. The useful-DSP matrix measures stepped controls and modulation, not DAW timing or individual callback tails.

**Superseded no-op baseline:** on 2026-09-03, Mac15,9 / M3 Max / arm64, macOS 26.6.2, rustc 1.98.0 (88d9e12ae 2026-08-18), the former stereo + sidechain no-op harness reported 49–53 ns without events and 477–499 ns with 64 events; two runs' medians agreed within roughly 4%. That workload and raw-alias boundary differ from the current implementation. Those numbers cannot establish current control/DSP costs or support the former conclusion that there was no material cost to optimize.

## Lifecycle / negative space

Executable current coverage includes:

- create/init/destroy without activation;
- result-based activation failure + same-instance retry;
- activation panic + same-instance retry;
- activate/start/process/stop/deactivate;
- process panic mapping to host processing failure followed by clean stop/deactivation;
- repeated activation with changed sample rate/block bounds;
- reactivation with a different policy-accepted audio layout;
- rejection of structurally valid but policy-unsupported audio I/O before product activation;
- processor transfer between host audio threads without simultaneous mutation;
- repeated instance creation/destruction;
- callback dimension/event/endpoint rejection before product DSP;
- main-thread synchronous host re-entry during state-rescan and latency-change calls.

Pinned validator/fuzz additionally exercises lifecycle sequencing.

## Panic / FFI boundary

`chassis-runtime` forbids unsafe code. Clack owns raw CLAP ABI lifecycle/descriptor borrowing and panic containment. Chassis owns sample-pointer/alias classification and reference construction in the narrow `chassis-clap/src/raw_audio.rs` boundary; host allocation/concurrency obligations remain explicit. The [audit](../research/clack-pinned-adapter-audit.md) records those invariants and the reviewed local plugin patch that returns process failure without synchronous reporting.

Pinned Clack wraps plugin FFI handlers in `std::panic::catch_unwind`. Chassis executable evidence establishes:

- an activation panic is caught, reported as activation failure, and the plugin remains inactive/reusable;
- a process panic is caught and returned to the host as processing failure; the host can stop and deactivate, but cannot start the same activation again;
- reset and post-reset tail panics leave the last published tail intact and prevent DSP, reset and processing starts in both precision wrappers until fresh activation.

Direct-runtime tests distinguish retriable preflight rejection from terminal DSP, tail and restart-hook failure. They check that a prepared-state load already adopted before a failure remains saveable, without any timed endpoints from the failed block. The shared-publisher test measures zero callback allocations and frees when DSP fails and when a later block is refused. The publisher rejects new requests and the retired resource remains available off audio.

The failure-lifecycle change passed the workspace suite with all features (399 cases, including the separately run long Loom case), strict Clippy and API docs, dependency checks, and the native prepared-resource shutdown probe on macOS arm64. The four release bundles also passed the pinned CLI validator with zero failures or warnings and passed five-second fuzz runs. The CLAP host fixture exercised both restart sources; these headless results do not refresh REAPER qualification.

Test-only allocator instrumentation uses `GlobalAlloc` forwarding with explicit safety comments and does not alter the production unsafe boundary.

Adapter-owned unsafe code is isolated in the raw audio module, with explicit discharged/host invariants and `unsafe_op_in_unsafe_fn` denied. The vendored plugin delta retains Clack's existing FFI access and panic-containment invariants; it adds no sample-reference construction. Focused Miri tests cover f32/f64 exact pairs, disjoint/shared-input topology, partial/cross-channel/cross-port writable rejection, and empty views; native actual-entry tests cover acceptance and rejection. These checks are not a proof for arbitrary invalid C pointers.

## Re-entrancy evidence

The exact Clack pin is required because published 0.1.1 predates the main-thread re-entrancy safety fix. Chassis exercises the relevant behavior directly:

- state load calls the host parameter-rescan extension;
- the host immediately re-enters plugin extension discovery;
- activation calls the host latency-change extension;
- the host immediately re-enters plugin latency extension discovery.

Bitwig remains useful real-world confirmation when available, but main-thread re-entrancy is no longer an untested semantic assumption.

## Latency / PDC evidence

Implemented semantics:

- one processor establishes `LatencySamples` during activation;
- `InstanceRuntime` snapshots it for the active lifetime;
- deactivation removes it and reactivation may compute another value;
- CLAP exposes the snapshot through `PluginLatency` and calls the host latency-change hook when activation changes it.

The deliberate delayed probe reports 64 samples at 48 kHz and its stereo impulse emerges exactly at sample 64.

The [REAPER smoke](#reaper-786-smoke--2026-11-30) checks sample-exact PDC with the exported probe at 48 and 96 kHz, including uncompensated controls. The separate [requested-restart probe](#reaper-requested-restart--2026-11-30) checks in-place reactivation and reported PDC changes during playback.

Additional-format parity is a gate for a selected adapter, not a prerequisite for the initial core; see [cross-format qualification](#cross-format-differential-gate).

### Offline edit and stateful chain at 7ec480b

Local Apple Silicon macOS, Rust 1.100.1. Both locked workspace suites passed (401 default, 408 all features), as did fmt, all-target all-feature Clippy, deny and machete. Deny warned about yanked transitive dev dependency `pin-project-lite` 0.2.17. The local Git [external consumer](../../.github/scripts/check-external-clap.py) ran both examples against only the pinned runtime and packaged the CLAP fixture. No validator, device, host or timing claim follows.

- [Offline edit](../../examples/clap-conformance/dsp/examples/offline_edit.rs): a preset retains the plain 6.25% gain, not its 0.25 source coordinate. Fresh renders with 8+8, 3+4+4+5, 5+5+5+1 and sixteen single frames matched the independent trim oracle bit for bit and saved identical final bytes. Without the initial anchor the normalized ramp failed admission (`MissingSourceCoordinate`); omitting the anchor at frame 3 instead changed that sample without changing final bytes.
- [Stereo chain](../../crates/chassis-runtime/tests/support/linked_composition/chain.rs): two gain instances around a delayed gain matched the dry/wet oracle offline (8+8) and in callback mode (4+6+5+1). Source frame 4 mapped to block offset 4 or 0 and emerged at frame 7. Thirteen input frames plus three silent frames recovered the final impulse. The stereo-only route rejected a stage requiring a sidechain. The measured paths allocated and freed nothing; the caller loops over three stages, two channels, at most eight frames and one event per block. Setup and teardown stay outside the count.
- A rejected delay activation left the old three-frame impulse, base, normalized coordinate, held modulation and open gesture intact. Fresh preset restore recovered no impulse. For a two-frame replacement the caller explicitly carried the latest coordinate and modulation, closed the old gesture and used fresh compensation. The new instance rejected the old token. This serialized edit does not prove concurrent reconciliation, arbitrary custom-state transfer or continuous history. The [live merge](#live-parallel-merge-in-a-direct-embedding) separately checks publication and retirement.

Reproduce with `cargo test --locked -p chassis-conformance-dsp --example offline_edit` and `cargo test --locked -p chassis-runtime --all-features --test realtime_alloc linked_composition`.

### Live parallel merge in a direct embedding

The [allocation fixture](../../crates/chassis-runtime/tests/support/linked_composition/live_latency.rs), enabled by `shared-preparation`, uses caller-owned SPSC lanes to replace one active branch and its dry delay together. The old plan keeps processing while a worker is late. The caller prepares a newer activation with a different reported latency, installs both branches at the next block boundary, and discards the now-stale worker result. The upstream gain instance is not replaced: timed steps and their committed values carry across the edit.

Both stereo outputs match a sample oracle and all four measured callbacks allocate and free nothing. The displaced, stale and final plans are destroyed on the control thread. A disposable build that kept the old dry compensation failed the oracle. This fixture resets both delay histories at the switch; it does not demonstrate gapless replacement, an arbitrary graph, or general plan scheduling.

## State/adversarial tests

Treat host state as untrusted bytes. Keep coverage for malformed/truncated/oversized input, invalid types/numerics, wrong product/schema, unknown parameters, migration chains, resource exhaustion, and failed loads leaving live state unchanged.

`InstanceRuntime` complete-state export/load derives identity/version from its `ComponentSchema`; construction and loads use component-owned defaults/validation/migrations. Schema-only construction and per-load policy overrides are removed. The resource-backed state fixture processes while custom resources are stale, proving that frozen DSP parameters/withheld trajectories cannot overwrite saveable desired state. Lower parameter-store serialization helpers do not constitute a second component identity authority.

Retain golden fixtures for every released schema. The current CHSS v1 envelope remains provisional pending its explicit compatibility policy and the [state-format promotion gates](state-format.md#v1-promotion-gates-still-open) for selected supported boundaries. An unselected second format is not an initial-core prerequisite.

### Historical CHSS restore and bounded fuzz — 2026-11-30

The [actual-entry regression](../../crates/chassis-clap/tests/host_state_policy.rs) loads the unchanged [CHSS v1 fixture](../../crates/chassis-runtime/tests/fixtures/state-v1.chss) from `5512ae9` via `InstanceRuntime::apply_state_bytes` and through the CLAP state extension on an activated instance. Both migrate the component schema from 1 to 2, renaming `parameter/old_gain` to `parameter/gate` at 0.25, and save identical current bytes. Both reject unsupported envelope versions, other component identities, newer component schemas, and out-of-range replacements without changing the accepted save. The direct runtime additionally checks the error phase, and the activated CLAP test checks the visible value after each rejection. Changing the migration to match the wrong old key makes the test fail.

On macOS arm64, a disposable AddressSanitizer/libFuzzer target exercised the decoder at `62a8404` with Rust nightly `6c709eb42`, `cargo-fuzz` 0.13.2, and `libfuzzer-sys` 0.4.12. The corpus started with the historical fixture and a mixed-type document covering all seven tags, UTF-8, out-of-order keys, and negative zero. Each input used both default and smaller limits (256 total bytes, 20-byte component ID, 8 entries, 24-byte keys, 128-byte payloads). When decoding succeeded, the target checked size accounting, re-encoding under the same limits, and canonical round trips. A success under the smaller limits also had to agree with the default decoder.

The run reported **11,855,231 inputs in 91 seconds** without a crash or assertion failure (90-second budget, seed `20261130`, maximum generated input 8 KiB). It did not exercise near-default 1 MiB input sizes.

The maintained [decoder fuzz workspace](../../tools/chss-fuzz/README.md) adds a `near_limit` target. Each compact recipe starts from a valid document exactly at the default total limit, then mutates metadata or payload bytes and can truncate or extend the input by up to 256 bytes. The oracle checks canonical round trips for accepted documents and requires `TotalSizeTooLarge` for any over-limit input. In a disposable build that skipped the size check at 1 MiB plus one byte, the oracle caught the resulting wrong error.

With the same nightly and sanitizer on macOS arm64, the maintained targets exercised the codec at `8783e88`: `decode` ran **22,229,269 inputs** (maximum 8 KiB; seeded with the historical fixture) and `near_limit` ran **378,479 recipes** (maximum 128 recipe bytes; started from an empty corpus). Both ran for 181 seconds with seed `20261201`, a five-second per-case timeout and a 1,024 MiB fuzzer RSS limit. Neither found a crash or assertion failure. A follow-up pre-release run at `68eb3e8` kept the same targets, bounds, toolchain and platform, changed the seed to `20261207`, and raised the budget to 300 seconds per target. It finished **46,838,765 raw inputs and 706,918 near-limit recipes**, each in 301 seconds, without findings. These are bounded regression runs, not a per-decode memory measurement, sustained fuzzing across platforms, or a compatibility promise.

## Host matrix

| Host / harness | Platform | Status | Evidence |
| --- | --- | --- | --- |
| Clack in-process host harness | Linux/macOS/Windows CI | [passed at `ddda1d7`](https://github.com/nijaru/chassis/actions/runs/48905232607) | Native notes/expression and MIDI 1/SysEx/UMP, f32/f64 audio, buffers, event bounds, state and resource transitions, lifecycle, latency and failures |
| Pinned `clap-validator` + reviewed generator corrections | Linux/macOS/Windows CI | [passed at `bda43eb` with timing warnings](#m4-candidate--bda43eb) | All four packaged fixtures validated and fuzzed; the validator does not generate UMP/SysEx coverage |
| REAPER 7.86 | macOS arm64 | [render and live restart smoke at `bda43eb`](#reaper-786-candidate-refresh) | Scan, sample-exact automation, save while playing, reopen, PDC at 48 and 96 kHz, and both live restart paths at 48 kHz |
| REAPER 7.79 | macOS arm64 (M3 Max) | 2026-09-06 baseline | At 48 kHz: sample-exact square automation, state load at Trim 0.25 and 0.75, active automation save/replay, and 64-sample PDC |
| Bitwig | — | not run | production-host re-entrancy confirmation remains useful when available |

REAPER 7.79 reported success from `TrackFX_SetParamNormalized` on an inactive CLAP without delivering a change. FabFilter Pro-Q 4 (CLAP) behaved the same way; ReaEQ (VST) applied immediately. The current test edits only while playing and uses native envelopes for automation.

### REAPER 7.86 candidate refresh

At `bda43eb`, the isolated [smoke below](#reaper-786-smoke--2026-11-30) passed on the same Mac and output device with Rust 1.98.0. Both active saves occurred at 0.246 s with canonical CHSS Trim 0.25. All eight reopened renders matched bit for bit, including both uncompensated controls. Both live restart paths reported 64 → 128 → 64 samples on the same enabled FX slot. This was a same-build check, not session upgrade or gapless playback evidence.

The [full smoke below](#reaper-786-smoke--2026-11-30) passed at `ddda1d7` on Mac15,9 (M3 Max, macOS 26.7.3 build 25G342, MacBook Pro Speakers). REAPER 7.86/macOS-arm64 scanned the Rust 1.98.0 release bundles in a fresh temporary profile.

- All eight stereo float renders were bit-exact: dry, automation, both reopened projects, and compensated and uncompensated mixes at 48 and 96 kHz. The automation and preset projects were saved during playback at 0.246 s and 0.225 s respectively. Both held canonical CHSS with Trim 0.25.
- At 48 kHz, both the processor request and the separate state recall changed reported PDC from **64 → 128 → 64 samples** while playback advanced on the same enabled, online FX slot. State recall preserved the zero Long Delay parameter and returned the expected CHSS bytes.

This run reopened projects written by the same candidate. It did not test older sessions, trace native instance identity, repeat the restart-suppression controls or measure live audio continuity.

### REAPER 7.86 smoke — 2026-11-30

For window-free testing, use the Rust host fixtures (including `cargo test -p chassis-clap --locked --test host_restart --test host_state_policy`) and the pinned CLI validator. They exercise the actual CLAP entry but do not replace DAW qualification. The REAPER harness launches the GUI app from the CLI; `-noactivate` and `-nosplash` do not make it headless. Run it in a session where the windows will not interrupt active work.

Run the [manual smoke](../../tools/reaper-qualification/verify.py) in a logged-in macOS arm64 session with Python 3.10+, Rust and REAPER installed. Supply the name of an existing CoreAudio output device. The script builds and packages the release artifacts, uses a temporary `-cfgfile` profile and scans the temporary bundle directory. It does not install plug-ins or edit the usual REAPER profile. The active-save and live restart checks play a quiet test signal; no screen or keyboard automation is needed.

```sh
RUSTUP_TOOLCHAIN=1.98.0 python3 tools/reaper-qualification/verify.py \
  --output-device 'MacBook Pro Speakers'
```

Omit `--case` for the full smoke (two REAPER launches). The first process starts each case from an empty project, performs the live checks and saves projects. After it exits, Python checks the saved CHSS. A second process reopens the projects one at a time and renders with their saved settings. This separates saving from reopening, but cases within a phase share a process. Python verifies the case order and every rendered sample. Each phase has a 30-second budget per job plus 60 seconds for the initial scan. REAPER may display an evaluation prompt; the harness does not interact with it.

For both live restart paths in **one launch**, append `--case restart-dsp --case restart-state`. For a focused save/reopen round trip, select `--case active` (automation) or `--case preset` (state only).

On Mac15,9 (M3 Max, macOS 26.7.3 build 25G342), REAPER 7.86/macOS-arm64 loaded the release artifacts from `1ceb9277dccf96f9696ed3c9045b596a1e14aaff`, built with Rust 1.98.0. All eight stereo float renders matched every sample:

- **Dry and automated:** the no-FX render matched the input. Trim started at 0.25 and changed to 0.75 and 0.5 at exactly frames 24,000 and 36,000 of a 48 kHz render. A project saved while that envelope was playing produced the same audio after reopening in a new process.
- **State without automation:** an edit to 0.25 during playback was saved without an envelope. The new process rendered the entire project with that gain, not the 0.5 default. The active automation and state-only saves both contained the expected canonical CHSS document with Trim 0.25, decoded using the workspace codec.
- **PDC:** REAPER mixed the delayed and dry tracks to exactly `2*x[n]` at both 48 and 96 kHz. With PDC disabled on the wet track, the same projects rendered `x[n]+x[n-delay]`, with delay 64 and 128 samples respectively. The negative control rules out a silently bypassed or missing delay plug-in.

All eight renders and both CHSS checks passed again at `6571462`, `e6d5d60`, and `04b09b7`. At `04b09b7` all four macOS release bundles passed the pinned validator without failures or warnings and passed five-second, two-worker fuzz runs.

The smoke now also runs two independent live cases with the [delayed probe](../../examples/clap-delayed-probe/src/lib.rs). At `04b09b7`, both went from **64 → 128 → 64** samples of reported PDC while playback advanced and the same FX slot remained enabled and online. `restart-dsp` moves the Long Delay control across its activation threshold. `restart-state` recalls two documents generated with the workspace CHSS codec, keeps the parameter at zero, and compares the host's returned CHSS byte-for-byte. That case cannot trigger the processor request by changing a parameter: an active processor retains its original custom-state selection. Removing only the corresponding restart request in each disposable control build left the edit visible but kept reported PDC at 64 for the two-second observation. Neither live case measures audio continuity, and the FX GUID does not establish native instance identity. The separate earlier probes below traced that identity.

The focused two-launch smoke repeated both live cases on the `37027fa` runtime and CLAP code after the state-admission and failure-lifecycle changes. REAPER 7.86 on macOS arm64 again reported **64 → 128 → 64** on the same enabled FX slot during advancing playback. State recall also matched the canonical CHSS readback. The two cases took about 11 seconds including build and packaging. A separate `--case active` run saved the project while playing, decoded its canonical CHSS, and reopened it for a bit-exact 48,000-frame render. The other seven renders and restart-suppression controls were not repeated.

### External CLAP build and REAPER scan — 2026-11-30

A separate Cargo project used the conformance source from `d62c64e` and pinned both dependencies to that GitHub revision, with no Cargo overrides. The [native packager](../../tools/package-clap.py) staged the resulting macOS arm64 library twice at the same output path. REAPER 7.86 scanned the external bundle in an isolated profile. The 48 kHz automation, active-save/reopen and preset/reopen renders were bit-exact; the saves independently decoded and re-encoded as the expected CHSS. The pinned validator passed **35 tests, 0 failures, 0 warnings, 9 skips**, and the external package passed a separate five-second two-worker fuzz run. The stock eight-render smoke also passed using the new packager.

A separate short session check used the same external bundle and 16 playing tracks with anticipative FX disabled. ReaScript alternated Trim 0.25 and 0.75 through `clap_chunk`, verified each state immediately by reading it back, and made **1,600 recalls in 8.889 seconds** of advancing playback. The project saved during playback held eight of each state; a fresh process rendered the mix bit-exactly against the summed gain. This checks repeated recall, instance isolation and project restore, not live audio continuity or an xrun threshold.

These runs exercise the downstream build-to-host path without installing plug-ins or treating signing and distribution as covered. The CLAP Conformance matrix now packages and validates the separate-root consumer on each native runner; real-host evidence remains scoped to REAPER/macOS arm64.

### REAPER requested restart — 2026-11-30

On the same REAPER 7.86/macOS arm64 setup, a disposable CLAP built from `6571462` with Rust 1.98.0 used the same delay pattern as [`host_restart.rs`](../../crates/chassis-clap/tests/host_restart.rs). A Boolean control chose 64 or 128 samples at activation. The processor continued using its old delay and requested restart when processing saw the other setting. Only activation and destruction logged instance identity, delay and whether the processor had detected a change.

With the transport playing at 48 kHz, two ReaScript parameter edits took REAPER's `TrackFX_GetNamedConfigParm` result for `pdc` from **64 → 128 → 64**. Each preceding activation was destroyed after detecting the change; each replacement used the same instance identity. The script did not stop playback or toggle the FX offline. In the control build, suppressing `Processor::restart_requested()` left the edit visible and the change detected in DSP, but REAPER stayed at 64 samples and did not reactivate, even after the script stopped transport.

This qualifies the processor-requested transition on that REAPER build. It does not measure live audio around the transition or prove a gapless restart. State-load restart has its own probe below.

### REAPER state-load restart — 2026-11-30

A disposable variant of the delayed probe, built from `e6d5d60` with Rust 1.98.0, selected 64 or 128 samples at activation from the CHSS Boolean `state/long-delay`. The component did not implement a DSP restart request. Only activation and processor destruction logged the retained component definition's identity and delay.

In an isolated REAPER 7.86/macOS arm64 profile at 48 kHz, ReaScript used `TrackFX_SetNamedConfigParm` with `clap_chunk` to load base64-encoded CHSS documents for the same component and schema, first `true`, then `false`. Both loads and both observations occurred while playback was running and the playhead kept advancing. `TrackFX_GetNamedConfigParm` reported PDC **64 → 128 → 64** and returned the corresponding saved CHSS bytes. The trace showed each preceding processor destroyed before reactivation on the same component definition. The script did not stop transport or toggle the FX offline between loads.

As a control, suppressing only the adapter's successful-state-load restart request left the newly loaded `true` state saveable, but PDC stayed at 64 and the processor was not reactivated during the one-second observation. The control separates state acceptance from host restart. The probe does not measure audio continuity through the transition or qualify other hosts or preset-loading paths.

## Cross-format differential gate

The [shared trim reference](../../crates/chassis-clap/tests/exported_bypass.rs) runs the conformance effect from the same CHSS preset through direct offline processing and the actual CLAP entry in offline mode. At 48 kHz it checks 16 f64 stereo frames under `8+8` and `3+4+4+5` partitions. The normalized ramp starts from `4/16` at sample −1 and reaches `12/16` at sample 7; the independent square-law gain table drives CLAP plain steps and predicts each output sample. The test also checks canonical state before and after the timed changes and reopens CLAP's saved bytes in a fresh runtime.

Run `cargo test -p chassis-clap --locked --test exported_bypass offline_and_clap_match_a_partitioned_trim_trajectory_and_state`. On macOS arm64 with Rust 1.98.0, both paths and both partitions matched bit-for-bit. Replacing the normalized ramp endpoint with a step failed at sample 1 despite preserving the endpoints. CLAP's dense steps are reference input for this short test, not native ramp support or a production translation strategy. This is in-process evidence only; it does not test a VST3 wrapper, DAW, or device stream.

At `a8dd928`, [Rust CI](https://github.com/nijaru/chassis/actions/runs/47022321870) and [packaged CLAP validation, external consumer, and bounded fuzz](https://github.com/nijaru/chassis/actions/runs/47022321679) passed on their configured Linux, macOS, and Windows jobs. The native macOS unload probe also passed locally with Rust 1.98.0. No DAW or device run was repeated.

When another adapter is selected for supported deployment, render the same deterministic product state + input + automation/events through the supported formats and compare audio, state, identities, port configuration, automation timing, latency/tail, and editor-visible parameter semantics where implemented. This gate qualifies those adapters; it does not require adding VST3/AU or an editor to stabilize the initial core. Use bit-exact comparison for framework-only deterministic behavior when possible and explicit tolerances only where semantics require them.

### Standalone macOS output probe

Run `RUSTUP_TOOLCHAIN=1.98.0 bash tools/device-probe/run.sh` on a Mac with an available default output. The [Core Audio driver](../../tools/device-probe/output.c) reads the output rate and maximum slice size, requests two planar f32 client channels and clears both after rendering. It does not open an input, change hardware settings or play the test signal. CI links the driver with `--build-only` and separately tests synthetic callback partitions without hardware.

The [Rust fixture](../../tools/device-probe/src/lib.rs) loads the shared trim preset, places the first three signal frames at the end of the first device block and continues the normalized ramp in the next block. Each callback processes its full frame count. Only the 16 signal frames are captured, before silencing. The second run opens a fresh unit and stops it after the first processed block, then resumes the same activation. The application timeline pauses during that stop; each start establishes a new device sample-time origin. After disposal, the control thread checks both channels against the independent gain table and both offline partitions, checks final CHSS bytes and reclaims the runtime. The dyadic inputs and gains are exactly representable in f32.

On macOS 26.7.3 arm64 (Rust 1.98.0 release, Apple clang 21, UltraLite-mk5 default output), continuous and resumed runs each processed 32 blocks at 48 kHz, 512 frames per block and a 512-frame maximum. Both matched samples and state exactly, with no Rust allocator operations inside the render call, sample-time gaps within a start, or measured render intervals longer than one block period. The timer covers DSP and output clearing, not scheduling delay. These checks do not measure hardware underruns, device latency, system allocations or audible output. Controlled stop/start does not qualify hot unplug, route changes or recovery at a different rate.

`cargo test --release --locked --manifest-path tools/device-probe/Cargo.toml` covers single-frame and varying block sizes. The Rust-only test also passed strict-provenance Miri (`4d56d8a174`); it does not run the native driver or standalone allocator counter.

### VST3 parameter queue probe

Run the [isolated queue probe](../../tools/vst3-probe/README.md) with `cargo +1.98.0 test --release --locked --manifest-path tools/vst3-probe/Cargo.toml`. The Rust host fixture implements `IParamValueQueue`; the projector reads it through a borrowed VST3 vtable. It renders the shared CLAP/offline trim reference bit-for-bit under both partitions and matches canonical CHSS. A second sequence checks multiple slopes, an adjacent-sample jump, a carried −1 anchor, and an empty-queue hold at an absolute tolerance of `8 × f64::EPSILON` on this fixture's samples. That tolerance is not a guarantee for other workloads.

The fixture admits at most eight frames and eight compact records per block. Strict, distinct offsets leave room for an explicit zero anchor whenever the incoming queue omits zero. The accepted maximum anchored case records no calling-thread allocation or deallocation. Invalid counts are rejected without fetching points; malformed points and an unseeded implicit anchor leave input audio and state unchanged. An injected DSP failure returns the runtime error, preserves the previous endpoint and CHSS, and prevents further DSP in that activation. The failure result here is a Rust `Result`, not the host's VST3 `tresult`.

All five cases passed locally on macOS arm64 with Rust 1.98.0 in release mode and with strict-provenance Miri (`75a3786afb`). A mutation that used the −1 value at offset zero instead of clipping the segment failed the shared reference at sample 0. At `d3036ca`, the release probe passed in [Rust CI](https://github.com/nijaru/chassis/actions/runs/47024861667) on Linux, macOS, and Windows, and [CLAP packaging, validator, and fuzz checks](https://github.com/nijaru/chassis/actions/runs/47024861537) passed on all three platforms.

Those queue-only cases do not exercise `IAudioProcessor` or audio ABI buffers. The separate test below adds that boundary.

### VST3 audio processor probe

The [process cases](../../tools/vst3-probe/tests/support/processor_cases.rs) call the actual `IAudioProcessor` vtable through a local Rust host. They negotiate offline stereo f64, reject f32, enforce the setup frame limit, and pass host-owned `ProcessData`, audio buses and `IParameterChanges`. Both block partitions match the shared output bit-for-bit with either disjoint or exact in-place buffers and save the expected canonical runtime state. Successful calls in that matrix had zero measured calling-thread allocations and deallocations.

Four cases cover malformed setup and blocks, alias/list rejection, sample output parity, and DSP failure. The bounded copy adapter rejects writable overlap except exact corresponding pairs; rejected blocks leave audio, output flags, and state untouched. Returned DSP failure and an injected unwind return non-success `tresult`s without writing the partially rendered scratch to host buffers or committing the endpoint. The failed run refuses further processing and restart, then recovers on fresh activation. The caught panic payload is reclaimed during control-side deactivation. Replacing the returned error with `kResultOk` failed the error-status regression.

All nine queue and process tests passed locally on macOS arm64 with Rust 1.98.0 in release mode and with strict-provenance Miri (`75a3786afb`). At `62d3c57`, the probe passed in [Rust CI](https://github.com/nijaru/chassis/actions/runs/47028459705) on Linux, macOS, and Windows; [CLAP packaging, validator, and fuzz checks](https://github.com/nijaru/chassis/actions/runs/47028459715) also passed on all three platforms.

The process cases do not qualify the full `IComponent` lifecycle, bus layouts beyond stereo, zero-frame flush, cross-thread host behavior, deadlines, a C++ host, a DAW, or a packaged VST3. The next probe adds the state stream boundary.

### VST3 state stream probe

The [state cases](../../tools/vst3-probe/tests/support/state_cases.rs) save completed DSP state through `IComponent::getState` and partial `IBStream` writes, load the same bytes through short reads into a fresh component, and verify canonical bytes and bit-exact recalled gain. This is inactive load and serialized save only; an active load is refused before touching the stream.

The sequential reader consumes at most the 1 MiB CHSS budget plus one byte, treats `kResultOk` with zero bytes as EOF as Steinberg's `MemoryStream` does, and propagates any other status. It rejects bad reported counts, truncation, trailing bytes, and invalid parameter values without replacing state or the previous source anchor. Writes also reject no progress and impossible counts; a host stream can contain a partial prefix after failure, but instance state is unchanged. An injected admission panic returns `kInternalError` without committing state or unwinding across the vtable. Reinterpreting `kResultFalse` as EOF let a complete candidate commit after a reported stream failure and failed the regression.

A successful plain load preserves the exact `0.3` gain and clears the old exact source coordinate. Without a newly seeded origin, these Rust host cases reject an implicit ramp until the source supplies a new explicit offset-zero point. The SDK allows the host to omit that point; the [native restore case](#vst3-native-host-restore-probe) tests a separate handoff. No active or concurrent load is covered.

All 13 probe cases passed locally on macOS arm64 with Rust 1.98.0 in release mode and under strict-provenance Miri (`75a3786afb`). At `892cfba`, the isolated probe passed in [Rust CI](https://github.com/nijaru/chassis/actions/runs/47070252992) on Linux, macOS, and Windows. [CLAP packaging, validation, and fuzzing](https://github.com/nijaru/chassis/actions/runs/47070253001) also passed on all three platforms.

### VST3 native host restore probe

Run `RUSTUP_TOOLCHAIN=1.98.0 bash .github/scripts/check-vst3-native-host.sh`. The [C++ host fixture](../../tools/vst3-probe/tests/native-host.cpp) uses Steinberg's pinned interface headers, queries the Rust component for `IAudioProcessor`, and calls the actual VST3 state, controller, queue, and processing vtables. The host sends one CHSS preset to `IComponent::setState` and `IEditController::setComponentState` through short reads. It takes its starting position from `getParamNormalized`; a failed controller restore leaves that presentation unchanged.

The processor computes the same representative off the callback at activation. It is a new source origin agreed for this restore, not reconstructed provenance. Event-free output and CHSS remain exact at plain gain `0.3`, which does not survive a normalized round trip under this mapping. The first ramp contains only a point at sample 3. The fixture checks both stereo outputs against a normalized interpolation from sample −1 followed by square-law mapping (absolute tolerance `4e-16`). The next implicit ramp starts from the first completed endpoint, not the restore seed. The final CHSS matches the expected plain endpoint byte for byte.

The native case passed locally on macOS arm64 with Rust 1.98.0 and Apple clang 21. Removing the restore seed failed the first implicit ramp check. All 13 Rust-only cases still passed in release mode and under strict-provenance Miri (`75a3786afb`); Miri does not execute the C++ case. At `bea030d`, [Rust CI](https://github.com/nijaru/chassis/actions/runs/47073981392) passed the C++ case on Linux and the Rust-only probes on Linux, macOS, and Windows. [CLAP conformance](https://github.com/nijaru/chassis/actions/runs/47073981643) also passed on all three platforms.

This is an in-process C++ host, not a Steinberg validator or DAW. It controls restore order and agrees to start automation from the controller presentation. Whether a real host follows that order or supplies a different automation origin is still untested. The fixture bypasses unrelated component lifecycle calls, and does not qualify cross-thread handoff, active recall, or package loading.

## Release evidence

The tested candidate is a pinned integration baseline. Before marking the core stable, ratify the supported Rust API and feature set, minimum compiler policy, and CHSS read/write and migration commitments separately. Same-pin recall and one successful historical migration are not promises to read all earlier pre-alpha state. Linux and Windows native validation is not a DAW support claim.

A release advertised for commercial plugin use must record:

- Rust/tool versions;
- supported OS/architectures/formats;
- native validator results;
- tested DAW matrix;
- identity/state fixtures;
- realtime/performance evidence;
- known limitations.

Evidence, not confidence or source availability, earns production status.
