# Validation

## Automated headless gates

Choose the smallest check that exercises the change. No automated job requires a DAW or audio device.

| When | Checks |
| --- | --- |
| During development | Run the affected package or integration test, e.g. `cargo test --locked -p chassis-runtime --test realtime_alloc`. Use `--all-features` for shared preparation. |
| Push to main | [Rust CI](../../.github/workflows/ci.yml) on Linux: formatting, Clippy, rustdoc, dependency policy, default core and all-feature workspace tests, standalone Rust probes, [isolated core consumers](#isolated-core-consumers), [independent offline application](#independent-offline-application), [M4 upgrade](#sdk-upgrade-rehearsal) and native unload. |
| Pull request or manual qualification | Full Rust CI adds macOS and Windows default-feature tests and shared-preparation checks, macOS unload and device linking, Linux and macOS native VST3 hosts and exhaustive Loom model. [CLAP Conformance](../../.github/workflows/clap-conformance.yml) runs independently on all three platforms. |
| Candidate review | Dispatch both workflows on the same revision. Check the tested SHA, not just the branch. Repeat affected [cost](#realtime-allocation-and-performance), [compatibility](#sdk-upgrade-rehearsal) and unsafe-boundary checks. Only test a named DAW when reviewing that integration. |

Markdown-only pushes and pull requests skip both workflows. Manual dispatch always runs the selected workflow. A green main push alone does not qualify a package or a platform matrix.

### Local checks

```sh
cargo fmt --all -- --check
cargo test --workspace --locked
cargo test --workspace --all-features --locked
cargo clippy --workspace --all-features --all-targets --locked -- -D warnings
cargo deny check
cargo machete
```

Use Rust 1.98.0 to reproduce CI. For changes to publication, run the exhaustive model separately:

```sh
cargo test --locked -p chassis-clap --test publication_loom -- --ignored
```

For changes to raw buffer projection, test the [audited boundary](../research/clack-pinned-adapter-audit.md) under both alias models. Check the affected actual-entry fixtures too. Miri cannot prove that a foreign host supplies valid storage.

```sh
MIRIFLAGS=-Zmiri-strict-provenance cargo +nightly miri test --locked -p chassis-clap --lib raw_audio::tests
MIRIFLAGS="-Zmiri-strict-provenance -Zmiri-tree-borrows" cargo +nightly miri test --locked -p chassis-clap --lib raw_audio::tests
```

### Headless media checks

At `c0898ad`, the [time conversion tests](../../crates/chassis-time/src/lib.rs), [standalone preset tests](../../crates/chassis-runtime/tests/visual_state.rs) and [window timing tests](../../crates/chassis-dsp/tests/spectral.rs) passed. The [display example](../../crates/chassis-dsp/examples/audio_visual.rs) matched a complete analysis under skipped and repeated requests with both portable and native spectral features. It also showed that selecting by window center alone can read future audio.

```sh
cargo test --locked -p chassis-time
cargo test --locked -p chassis-runtime --test visual_state
cargo test --locked -p chassis-dsp --features spectral --test spectral --example audio_visual
cargo test --locked -p chassis-dsp --features spectral-simd --test spectral --example audio_visual
```

These checks use one simulated timeline. They do not test concurrent publication, independent device clocks, GPU presentation or callback deadlines.

The [independent schedule test](../../crates/chassis-dsp/tests/presentation.rs) compares 400 blocks of 128 samples with and without metering, bit for bit. It checks presentation against full history with an explicit eviction cutoff, including 378 blocks without a request, repeated positions, seek and shutdown. Run `cargo test --release --locked -p chassis-dsp --test presentation`.

The thread-local heap probe observed no allocations or frees during the paired audio calls. The producer scans at most one extra block for peak and overwrites one fixed-size copyable reading. It has no wait, retry or resource release path. The display scans four slots. These bounds apply to the simulation, not a cross-thread implementation.

Run `cargo test --release --locked -p chassis-runtime --test presentation` for the threaded version. Rendezvous outside processing hold the reader back for 378 blocks and allow exact comparisons at quiescent points. A separate race checks four correlated slots against the returned publication number. The [telemetry unit tests](../../crates/chassis-runtime/src/telemetry.rs) force contention independently of thread scheduling. Neither race testing nor heap counting proves a deadline or exhausts possible interleavings.

The producer heap probe recorded no allocations or frees. Six callback schedules over 3,107 samples matched an offline reference of 24 full windows with 35 samples left over. Checks cover the four-reading eviction boundary, a seek with 127 samples pending and audio output against direct scaling. Metering scans each sample once. With at most 1,024 samples per call and up to 127 pending, at most eight windows complete. Each rotates four peaks and attempts one publication. On targets with 32- and 64-bit atomics, the writer claims an odd sequence by acquire-release comparison, release-stores the slots and then the even sequence. Readers acquire-load both sequence observations and the slots. Seeing a newer slot orders its preceding odd claim before the final sequence check; equal even observations exclude that overlap because the counter cannot wrap. Readers discard scratch after eight failed attempts. Test synchronization and channel destruction are outside the measured path.

### Mixed-rate clip boundaries

At `7932723` on macOS arm64 with Rust 1.98.0, `cargo test --release --locked -p chassis-time` passed seven checks including four [mixed-rate tests](../../crates/chassis-time/tests/mixed_rate.rs). The [placement rule](media-execution.md#mixed-rate-clip-boundaries) matched an independent integer comparison of tick starts for whole clips, adjacent crops together and each crop alone, at block sizes 1, 7, 64 and 512. The comparison covered every project frame, held gain and ordered edit, not just total duration.

- At 44,100 → 48,000 Hz, source `[1001, 1295)` occupied 320 project frames starting at 37. Source step 1,065 mapped to 107; the exact shared boundary at 1,148 mapped to 197.
- At 48,000 → 44,100 Hz, 160 source frames occupied 147 project frames. Source frames 1,013 and 1,014 both mapped to project frame 49. The intervening interval was empty; both edits arrived once at 49 and the second determined its gain.
- All 602,112 successive 64-frame source blocks in the forward direction mapped to 69 or 70 frames. Absolute boundaries yielded 41,943,040 project frames. Repeating the first rounded length gave 204,800 extra frames (4.267 seconds). Overflow in origin subtraction, rescaling or placement addition was rejected.

Workspace tests passed (551 default, 575 all features), as did formatting and warning-denied workspace Clippy on 1.98.0 and stable. These checks qualify timing only, not resampling or synchronization.

## Spectral slice output

At `a0a3ea5` on macOS arm64 with Rust 1.98.0, [slice tests](../../crates/chassis-dsp/tests/spectral.rs) compared each push and finish with uninterrupted callback synthesis at FFT sizes 2, 8 and 32. For every nonempty output, one fewer slot rejected the call before any edit or write. Corrected retries matched window timings and sample bits, and unused capacity retained its sentinel. Tests covered empty calls, partial hops, repeated finish, reset and switching from callback to slice delivery. Thread-local probes saw no heap activity during measured calls. A [clock boundary test](../../crates/chassis-dsp/src/spectral.rs) checked admission through the last padded window. The [preview example](../../crates/chassis-dsp/examples/spectral_preview.rs) retained its full-render crop comparisons.

Both `spectral` and `spectral-simd` passed two library tests, 17 spectral integration tests, three example tests and seven spectral doctests in release, plus eight benchmark correctness preflights each. Workspace tests passed (567 default, 607 all features), as did warning-denied DSP rustdoc, cargo-deny, cargo-machete and three isolated default-feature consumers. Formatting and warning-denied all-target all-feature Clippy passed on 1.98.0 and 1.101.0. No timing or callback deadline claim.

## Spectral visitor capacity

At `c2ac61e` on macOS arm64 with Rust 1.98.0, [spectral tests](../../crates/chassis-dsp/tests/spectral.rs) buffered three samples of an eight-point transform. Six more samples required two input visits and two final visits. The caller declined a three-slot destination without writing, retried only the six proposed samples with four slots and recovered the full nine-sample energy of 285 within 1e−12. Counts agreed with actual visits through empty, exact and partial endings. Checks covered channel isolation, reset, visitor errors and both count and remaining clock limits. Heap probes saw no allocation or release in the measured paths.

The [benchmark preflight](../../crates/chassis-dsp/benches/spectral.rs) compares predicted visits with actual deliveries while retaining its independent full-stream count and bin comparisons. Both `spectral` and `spectral-simd` passed eight preflights, 15 release spectral tests, three example tests and six spectral doctests each. Workspace tests passed (567 default, 603 all features), along with warning-denied DSP rustdoc, cargo-deny, cargo-machete and the isolated default-feature consumers. Formatting and warning-denied all-target all-feature Clippy passed on 1.98.0 and 1.101.0. No throughput or deadline claim.

## Spectral preview planning

At `2194bbe` on macOS arm64 with Rust 1.98.0, the [preview example](../../crates/chassis-dsp/examples/spectral_preview.rs) matched full-render crops for all 6,940 intervals across source lengths 1, 31, 32, 33 and 101. The 87-sample selection [391,478) used [352,512), first frame 11 and local crop [39,126). Shifting by one million hops kept the read length and crop unchanged. Restarting the frame count, removing either neighboring transient or processing the isolated selection changed the result.

[Planner tests](../../crates/chassis-dsp/tests/spectral.rs) covered rejection, pending history, partial final hops and last-sample selections near `usize::MAX` with FFT sizes 2, 8 and 65,536. At size 2 only two input samples were needed to reach absolute frame `u64::MAX`. The tests exercised both sides of the local clock limit without allocating the long source. Heap probes observed no allocation or release during planning.

Both `spectral` and `spectral-simd` passed 13 release spectral tests, three example tests, five spectral doctests and eight [benchmark preflights](../../crates/chassis-dsp/benches/spectral.rs) each. Workspace tests passed (567 default, 600 all features), as did warning-denied DSP rustdoc, cargo-deny, cargo-machete and three isolated default-feature regressions. Formatting and warning-denied all-target all-feature Clippy passed on 1.98.0 and 1.101.0. No timing comparison or stateful edit equivalence is claimed.

## Fallible spectral analysis

At `bdb29b1` on macOS arm64 with Rust 1.98.0, the [spectral tests](../../crates/chassis-dsp/tests/spectral.rs) filled a bounded feature destination at each of six windows for 19 samples and an eight-point FFT. Four windows completed during input; finalization supplied a partial hop and the trailing overlap. Both analyzers returned the same borrowed error, made no later visits and immediately accepted silence from center zero. A second channel with six samples already supplied retained its complete hop and partial input. Its window timings and complex bin bits matched independent analysis. Successful visits also matched across four input partitions. Thread-local probes observed no allocation or release during the measured visits, rejection and reuse.

Both `spectral` and `spectral-simd` passed 11 release spectral tests, three example tests, four spectral doctests and eight [benchmark preflights](../../crates/chassis-dsp/benches/spectral.rs) each. No timing comparison was run. Workspace tests passed (567 default, 597 all features), along with warning-denied DSP rustdoc, cargo-deny and cargo-machete. Formatting and warning-denied all-target all-feature Clippy passed on 1.98.0 and 1.101.0. The three isolated core consumers passed as default-feature regressions.

## Wildcard note targeting

At `9821465` on macOS arm64, [runtime tests](../../crates/chassis-runtime/src/events.rs) checked all 256 pairs of field-presence masks for port, ID, channel and key with matching concrete values, then one conflict per field in both directions. The [exported instrument](../../crates/chassis-clap/tests/exported_notes.rs) deferred an unnumbered completion across blocks while ID 42 was active. In the reverse case it reported ID 42 immediately and the unnumbered completion only after release. The same suite covered expression before onset, mixed ordering, callback heap activity and rejected feedback.

Rust 1.98.0 passed focused release tests (159 default, 167 all features, including ten exported note checks each), workspace tests (567/594), warning-denied runtime rustdoc, cargo-deny and cargo-machete. Formatting and warning-denied all-target all-feature Clippy passed on 1.98.0 and 1.101.0. The three isolated core consumers passed as regressions.

The [pinned validator](../../.github/workflows/clap-conformance.yml) was rebuilt with the repository patches and passed its three tests. The rebuilt note package passed 37 checks with seven skipped, no failures or warnings, and bounded fuzz (`-j2 -d5s`). This result covers that package, not a live host or callback deadline.

## Semantic note port edits

At `159bbe2` on macOS arm64, [event tests](../../crates/chassis-runtime/src/events.rs) compared all five note operations against independently constructed events at the same offset, with concrete and wildcard addresses. The [routed instrument](../../crates/chassis-runtime/tests/routing.rs) forwarded onset, expression and release to its output and returned `End` at the release offset on its input. The [output checks](../../crates/chassis-runtime/tests/native_notes.rs) rejected `End` retargeted to an output. Thread-local probes observed no allocation or release during routed processing and [mixed event echo](../../crates/chassis-runtime/tests/realtime_alloc.rs).

Rust 1.98.0 passed the runtime library and four focused release suites (149 default, 157 all features), workspace tests (565/592), warning-denied runtime rustdoc, cargo-deny and cargo-machete. Formatting and warning-denied all-target all-feature Clippy passed on 1.98.0 and 1.101.0. The three isolated core consumers passed as regressions, not note-routing tests.

## Automation alongside routed notes

At `46454fe` on macOS arm64, the [routing tests](../../crates/chassis-runtime/tests/routing.rs) compared direct delivery to translation from note port 7. The source ordered a gain set, note-on and MIDI message at offset 1, then a second set at 3. Both paths invoked DSP once, retained buffered realtime mode and playing transport, and produced stereo levels [0, 0.25, 0.25, 0.125] with held gain 0.25. Withheld controls yielded [0, 0.5, 0.5, 0.5] and retained unity gain. Captured note output matched; both paths also ran without a sink.

Mismatched frames, excess parameter events and an invalid withheld value reached neither DSP nor sink. A corrected retry ran once; a subsequent zero-frame call preserved gain. Note capacity, unmapped ports, reset and terminal sink failure remain covered. Thread-local probes observed no heap activity on the measured routed paths, including rejection and retry. This does not qualify callback deadlines.

Rust 1.98.0 passed the five release suites (routing, native notes, MIDI, realtime allocation and automation: 85 default, 91 all features), workspace tests (564/591), warning-denied runtime rustdoc, cargo-deny and cargo-machete. Formatting and warning-denied all-target all-feature Clippy passed on 1.98.0 and 1.101.0. All three [isolated consumers](#isolated-core-consumers) passed as regressions; they do not call the changed routing API.

## Authored linear ramps

At `96089b8` on macOS arm64 with Rust 1.98.0, [render tests](../../crates/chassis-runtime/tests/render.rs) compared rising and falling dyadic lines to independent source evaluation for plain and normalized ramps, including padding, one-sample intersections, empty blocks and out-of-order seeks. A four-interval line ending at `usize::MAX` crossed opposite maximum finite f64 values without overflow. Checks covered signed zero, invalid construction and a penultimate nonzero value across the maximum frame span. Fractional source values over 31 and 37 intervals agreed with integer-ratio references within one f64 epsilon in absolute error. The [custom fractional source](../../crates/chassis-runtime/examples/support/ramp_precision.rs) still checks its own exact anchor rounding.

The [compressor](../../crates/chassis-runtime/examples/support/compressor_ramp.rs) covered independent and offline schedules, missing-anchor divergence, separate f32/f64 buffers and delayed replay. The [range renderer](../../crates/chassis-runtime/examples/support/range_render.rs) reproduced 90 stereo frames after replay; cold start differed. The [normalized edit](../../examples/clap-conformance/dsp/examples/offline_edit.rs) passed two tests and produced identical audio and preset bytes across four schedules. The [Rust-only device fixture](../../tools/device-probe/src/lib.rs) passed without opening a device. Thread-local probes observed no heap activity in the measured paths. These checks do not establish callback deadlines or live-host behavior.

Default and all-feature release builds each passed 28 checks across render, embedded compressor and render doctests. Workspace totals were 621 default and 661 all features. Three isolated core consumer regressions, warning-denied runtime rustdoc, cargo-deny and cargo-machete passed. Formatting and warning-denied all-target all-feature workspace Clippy passed on Rust 1.98.0 and 1.101.0.

## Projected ramp events

At `844ea38` on macOS arm64 with Rust 1.98.0, [render tests](../../crates/chassis-runtime/tests/render.rs) compared borrowed slices and iterator output for empty, one-frame and longer intersections in plain and normalized coordinates. The source ran zero, one or two times respectively. Partial consumption exposed only the remaining events. Tests covered padding and offsets near the source and block limits. Thread-local probes saw no heap activity during the measured projection and consumption paths.

The [embedded compressor](../../crates/chassis-runtime/examples/embedded_compressor.rs) matched standalone f32 and f64 results and reproduced 90 stereo frames after replay. The [offline edit](../../examples/clap-conformance/dsp/examples/offline_edit.rs) passed two tests and produced identical audio and preset bytes across four schedules. The [Rust-only device fixture](../../tools/device-probe/src/lib.rs) passed its partition and state test. No device was opened. These checks do not qualify a plug-in format, live host or callback deadline.

Default and all-feature release builds each passed 23 checks across render, embedded compressor and render doctests. Workspace totals were 587 default and 627 all features. Three isolated core consumer regressions, warning-denied runtime rustdoc, cargo-deny and cargo-machete passed. Formatting and warning-denied all-feature all-target workspace Clippy passed on 1.98.0 and 1.101.0.

## Float step capacity

At `380e537` on macOS arm64 with Rust 1.98.0, [render tests](../../crates/chassis-runtime/tests/render.rs) compared the setup maximum with exhaustive projections for all 243 five-frame timelines with zero, one or two sets per frame, for widths zero through six. A sparse borrowed timeline with 20,000 sets spaced in pairs every 100,000 frames needed two slots at width 100,000 and four at 100,001. Tests also covered the exclusive `usize::MAX` boundary and corrected short-buffer retries. Thread-local probes saw no heap activity in measured queries and projections.

The [embedded insert](../../crates/chassis-runtime/examples/embedded_compressor.rs) checked three slots for four mix edits at a 64-frame ceiling. Both sample precisions matched standalone processing. Default and all-feature release builds each passed 36 checks across render, embedded compressor, aligned inputs and render doctests. Workspace tests passed (585 default, 625 all features), as did three isolated core consumer regressions, warning-denied runtime rustdoc, cargo-deny and cargo-machete. Formatting and warning-denied all-target all-feature Clippy passed on 1.98.0 and 1.101.0. The setup scan is not callback deadline evidence.

## Bounded float step projection

At `6b83a6b` on macOS arm64, [render tests](../../crates/chassis-runtime/tests/render.rs) checked decreasing positions, coincident sets, strict predecessor lookup, adjacent and repeated windows, empty input and positions near `usize::MAX`. Two slots for three points reported three required without writing. Exact and larger retries reproduced all three sets. An oversized frame range left scratch unchanged. Thread-local probes observed no heap activity during lookup, projection or rejection. This does not establish deadlines or a speedup over a forward cursor.

The [embedded compressor](../../crates/chassis-runtime/examples/embedded_compressor.rs) retained bitwise sample and held-value checks in both precisions. The [export](../../crates/chassis-runtime/examples/support/export_checks.rs) repeated an origin block after a drain and recovered the same coalesced offset-zero edit. The three focused release suites passed 33 tests each run, default and all features. All three [isolated consumers](#isolated-core-consumers) passed. The export produced 13 stereo frames (208 bytes); frames 11..13 matched after six input and six drain frames.

Rust 1.98.0 workspace tests passed (562 default, 589 all features), along with warning-denied runtime rustdoc, cargo-deny and cargo-machete. Formatting and warning-denied all-target all-feature Clippy passed on 1.98.0 and 1.101.0.

## SDK foundation review

At `5704ae1` on macOS arm64, the 23 commits in `013e787..5704ae1` changed no files under `crates/*/src`. The changes covered the [offline export](#offline-export-walkthrough), [external consumer](#independent-offline-application), [mixed-rate timing](#mixed-rate-clip-boundaries), tests, CI and documentation. `cargo +1.98.0 tree --locked --edges normal -p chassis-time -p chassis-dsp -p chassis-runtime` showed no normal dependencies for any of the three default packages. Optional features and adapters are separate.

Targeted release checks on Rust 1.98.0:

```sh
cargo +1.98.0 test --release --locked -p chassis-dsp --all-features --test dynamics --test true_peak --test spectral
cargo +1.98.0 test --release --locked -p chassis-runtime --all-features --example embedded_compressor --test lifecycle_negative --test semantic_state --test realtime_alloc
cargo +1.98.0 test --release --locked -p chassis-clap --test host_panic_containment --test host_main_only --test host_restart
```

All 111 passed (24 DSP, 79 runtime and 8 CLAP). These protect existing behavior. The [dynamics tests](../../crates/chassis-dsp/tests/dynamics.rs) infer reduction from nonzero audio, the [spectral checks](../../crates/chassis-dsp/tests/spectral.rs) cover successful synthesis and reset, and the [panic fixture](../../crates/chassis-clap/tests/host_panic_containment.rs) ignores restart requests. The separate [restart fixture](../../crates/chassis-clap/tests/host_restart.rs) counts ordinary latency and state restart requests. None establishes a failure-triggered recovery policy. No packaged validator, live host, device or callback timing run formed part of this review.

## CLAP terminal failure

At `f900325` on macOS arm64 with Rust 1.98.0, the [counting host](../../crates/chassis-clap/tests/host_panic_containment.rs) exercised both precision wrappers with f32 stereo processing and event-only reset probes. Missing audio ports were retryable without restart. A returned DSP error requested restart immediately. A process panic was first reported on stop; reset and tail panics were observed on a subsequent process or start. Repeating the fault after successful reactivation produced no second failure request. No failed processor was dropped before deactivation. The [latency probe](../../crates/chassis-clap/tests/host_restart.rs) also failed with a processor restart already pending and counted no duplicate.

Before the [start wrapper change](../research/clack-pinned-adapter-audit.md#processing-start-rejection), the failure sequence measured two allocations and two frees, and the isolated rejected start invoked the host logger once. Afterward the measured deterministic process, stop and rejected start paths recorded no thread-local heap operations or host log calls. Panic execution itself was excluded. The three release CLAP suites (`host_panic_containment`, `host_restart`, `host_conformance`) passed 10 tests; runtime lifecycle, realtime allocation and semantic state passed 68 with all features. Workspace tests passed (552 default, 576 all features), as did formatting and warning-denied all-target all-feature Clippy on 1.98.0 and 1.101.0, cargo-deny and cargo-machete.

The [workflow](../../.github/workflows/clap-conformance.yml) validator rebuilt at `b2f1d9b79b1d264a5747f46707d72b1aa40a02ef` with the repository patches passed its three tests. Packaged results (passed/skipped): conformance 35/9, delayed 33/11, note 37/7, MIDI 34/10, isolated conformance and stereo gain each 35/9. No failures or warnings. Bounded fuzz (`-j2 -d5s`) passed for all four workspace packages and stereo gain, including the walkthrough’s separate regression seeds. These checks do not establish host restart behavior, callback deadlines or live DAW support.

## Pre-release qualification scope

The [SDK baseline](sdk-baseline.md) is qualified at `90dd4b6` for the declared targets and headless workflows. The crates and CHSS bytes remain pre-alpha; no version, release or host-session compatibility is approved. A host run qualifies only the named integration. It cannot replace the headless checks.

### M4 baseline — `90dd4b6`

Rust 1.98.0. The [SDK baseline](sdk-baseline.md) is the qualified core boundary for direct embedding and CLAP export. Qualification does not authorize a release or a host-session claim.

- **Hosted checks.** [Rust CI](https://github.com/nijaru/chassis/actions/runs/50223012193) and [CLAP Conformance](https://github.com/nijaru/chassis/actions/runs/50223015740) passed on `90dd4b6`. Rust CI covered formatting, Clippy and rustdoc, dependency policy, all-feature workspace tests, isolated VST3 and device probes, the native VST3 host, macOS unload, exhaustive Loom, macOS and Windows default-feature and shared-preparation tests, and the external runtime consumer. CLAP Conformance covered four packaged fixtures, the external consumer, validator checks and bounded five-second two-worker fuzz on macOS arm64, Linux x86-64 GNU and Windows x86-64 MSVC.
- **Local checks.** On Apple M3 Max, macOS 26.7.4 arm64, AC power, the locked 403 default and 410 all-feature workspace tests passed, as did formatting, all-target/all-feature Clippy, rustdoc, deny (including the VST3 probe) and machete. The 13 VST3 probe tests, hardware-free device test and both prepared-unload cycles passed. All 228 useful-DSP preflights passed. The four native packages validated with 35, 33, 34 and 37 passing tests, no failures or warnings, and 9, 11, 10 and 7 skips; all four fuzz runs finished successfully. The same-revision external CLAP consumer passed with 35 tests passed, 9 skipped and no warnings.
- **Performance.** Two alternating old/new/new/old pairs compared `bda43eb` with `90dd4b6` using the locked release benchmark, thin LTO and AC power. All 228 preflights passed on both revisions. Median candidate-to-previous mean-batch p50 ratios were 0.991× bare DSP, 0.996× runtime and 0.997× CLAP; paired ranges were 0.900–1.083, 0.948–1.065 and 0.918–1.065. Median absolute repeat differences were 1.90% on the previous revision and 1.34% on the candidate. For 128 frames, stereo main plus stereo sidechain, shared evaluation and 64 events, CLAP p50s were 2.712–2.745 µs on the previous revision and 2.726–2.805 µs on the candidate. These are batch averages, not callback deadlines. The packaged validator and external consumer reported no denormal timing warnings in these runs.
- **Unsafe and lifecycle.** No production `unsafe` block changed between `bda43eb` and `90dd4b6`; Miri was not repeated. Prior raw-buffer Miri results still cover that code. The current revision's allocation tests, exhaustive Loom publication check and two native unload cycles passed.
- **Source and state.** The unchanged `ddda1d7` external consumer compiled against `90dd4b6`, restored its saved state, rendered the recalled gain and exported a validated CLAP (35 passed, 9 skipped). Replaying its lockfile matched except for the SDK source and passed the same checks. Current workspace tests pass the retained CHSS fixtures and rejections, including byte-identical direct and CLAP round trips. This qualifies the reviewed consumers, not arbitrary earlier state.

## Core conformance

Start with the [runtime](../../crates/chassis-runtime/tests) and [adapter](../../crates/chassis-clap/tests) fixtures. A passing test covers its own workload, not every product implementation.

| Boundary | Qualified behavior and limits | Proof entrypoints |
| --- | --- | --- |
| State/control | Independent parameter domains, custom-state transactions, save/reopen, frozen resource epochs, held external modulation, fixed CLAP save admission and read-only stream-descriptor ownership | `semantic_state.rs`, `host_state_policy.rs`, `host_custom_state.rs`, `stream_descriptor.rs` |
| Lifecycle/failure | Failed activation publishes no child/metadata; contained reset failure disables the activation; failed processing completes no base/modulation/tail endpoints. Already-written audio/history/output is not transactional; abandon damaged DSP | `lifecycle_negative.rs`, `host_panic_containment.rs`, `native_notes.rs`, `tail_bypass.rs` |
| Frames/layouts/buffers | Activation-selected frame and topology bounds, dense endpoint legality, separate/in-place access, accepted exact aliases and rejected partial aliases at the raw boundary | `host_frame_bounds.rs`, `audio_endpoint_runtime.rs`, `layout_sidechain_runtime.rs`, `host_conformance.rs` |
| Events/controls | Declared global controls, native note/expression addressing, opaque MIDI/SysEx/UMP, source-defined mixed order, explicit essential-output rejection retaining prior output. Per-note parameter modulation remains unsupported | `host_conformance.rs`, `exported_notes.rs`, `exported_midi.rs`, `native_notes.rs` |
| Capacity/observations | Independent event/count/byte attempt limits; rejected SysEx charges byte capacity. Telemetry rejects busy/exhausted publication without writes and bounds contended reads; only accepted snapshots replace display state | `exported_midi.rs`, `native_notes.rs`, `telemetry.rs` unit tests, `telemetry_alloc.rs` |
| Public authoring/composition | Effects, instruments, event-only processors and direct embedding. Linked stereo/real-sidechain processing composes two instances through caller-owned audio with timed typed controls and zero measured heap traffic; that workload is separate-buffer `f64`, not a new graph or CLAP fixture | `instrument_runtime.rs`, `exported_notes.rs`, `exported_midi.rs`, `realtime_alloc.rs` and its `support/linked_composition.rs` workload |
| Execution costs | Equivalent useful DSP through bare ordinary slices, direct runtime and actual CLAP; three consumed base/modulation trajectories, event-density and focused topology/exact-alias comparisons. Shared frame-major evaluation avoids repeated channel cursor work. Local batch-average measurements, not callback-tail or arbitrary-scale guarantees | `benches/adapter_overhead.rs`, `tests/benchmark_workloads.rs`; [conditions and results](#realtime-allocation-and-performance) |

### Offline edit and stateful chain at 7ec480b

Local Apple Silicon macOS, Rust 1.100.1. Both locked workspace suites passed (401 default, 408 all features), as did fmt, all-target all-feature Clippy, deny and machete. Deny warned about yanked transitive dev dependency `pin-project-lite` 0.2.17. The local Git [external consumer](../../.github/scripts/check-external-clap.py) ran both examples against only the pinned runtime and packaged the CLAP fixture. No validator, device, host or timing claim follows.

- [Offline edit](../../examples/clap-conformance/dsp/examples/offline_edit.rs): a preset retains the plain 6.25% gain, not its 0.25 source coordinate. Fresh renders with 8+8, 3+4+4+5, 5+5+5+1 and sixteen single frames matched the independent trim oracle bit for bit and saved identical final bytes. Without the initial anchor the normalized ramp failed admission (`MissingSourceCoordinate`); omitting the anchor at frame 3 instead changed that sample without changing final bytes.
- [Stereo chain](../../crates/chassis-runtime/tests/support/linked_composition/chain.rs): two gain instances around a delayed gain matched the dry/wet oracle offline (8+8) and in callback mode (4+6+5+1). Source frame 4 mapped to block offset 4 or 0 and emerged at frame 7. Thirteen input frames plus three silent frames recovered the final impulse. The stereo-only route rejected a stage requiring a sidechain. The measured paths allocated and freed nothing; the caller loops over three stages, two channels, at most eight frames and one event per block. Setup and teardown stay outside the count.
- A rejected delay activation left the old three-frame impulse, base, normalized coordinate, held modulation and open gesture intact. Fresh preset restore recovered no impulse. For a two-frame replacement the caller explicitly carried the latest coordinate and modulation, closed the old gesture and used fresh compensation. The new instance rejected the old token. This serialized edit does not prove concurrent reconciliation, arbitrary custom-state transfer or continuous history. The [live merge](#live-parallel-merge-in-a-direct-embedding) separately checks publication and retirement.

Reproduce with `cargo test --locked -p chassis-conformance-dsp --example offline_edit` and `cargo test --locked -p chassis-runtime --all-features --test realtime_alloc linked_composition`.

### Fractional automation

The [fractional ramp test](../../crates/chassis-runtime/examples/support/ramp_precision.rs) compares a plain wet mix against integer ratios evaluated at each source sample. The rise spans 31 intervals, the fall 37. Run `cargo test --release --locked -p chassis-runtime --example embedded_compressor`.

Across realtime and sequential offline processing, three schedules (one frame, irregular, 64 frames) and two starts (zero and frame 23 after replay), point offsets, kinds, anchors, endpoints, holds and completed values matched exactly. Equal partitions produced equal audio in both modes. Single-frame delivery matched the sample reference exactly. The largest observed absolute differences from the reference were 1.11 × 10⁻¹⁶ in interpolated mix and 6.94 × 10⁻¹⁸ in audio (rounded). Clipping introduces rounded intermediate anchors; different partitions need not be bit-identical. These numbers describe this signal and plain curve, not arbitrary mappings or DSP. The block heap probe observed no allocations or frees.

### Stateful playback after a seek

Run `cargo run --locked -p chassis-runtime --example embedded_compressor`. The [range render](../../crates/chassis-runtime/examples/support/range_render.rs) discards 1,061 frames of replay using 64 frames of stereo scratch. The selection starts 26 intervals into a 64-interval wet ramp, after a right-channel peak at frame 1,034. Both channels of all 90 frames in `1061..1151` matched a differently partitioned 1,200-frame continuous pass exactly, including the first and last frames. Starting cold changed the first left sample. This insert has no latency or tail; exact equality here is specific to this ramp and signal.

Cancellation after 16 replay blocks reported 1,024 frames consumed and written to discard, with no selection sink calls. After complete replay, cancellation after blocks of 1 and 17 frames reported 18 consumed and written. The retained stereo prefix and its frame positions matched continuous playback. Resuming at source frame 1,079 on the same active insert reproduced all 90 frames when joined to that prefix. Neither pass drained. This does not establish recovery after a stop, sink failure or drain.

All nine release example tests passed. Workspace tests passed with default and all features (504 and 528), along with formatting, all-target all-feature Clippy, cargo-deny and cargo-machete.

Run `cargo test --release --locked -p chassis-runtime --example embedded_compressor`. The [seek fixture](../../crates/chassis-runtime/examples/support/compressor_ramp.rs) compares a continuous stereo pass with an independently partitioned offline render. A transient at frame 10 drives a linked detector before a wet ramp over frames 11–75. Starting cold at frame 37 with the correct ramp anchor changes the first selected sample.

After a louder pass, resetting the active insert clears the detector but preserves the completed mix of 1. The caller separately restores the starting mix of 0 and resets five frames of stereo compensation. Replaying from zero with single-frame and irregular calls matched the continuous prefix and the offline selection through the last drained frame. The insert itself reports zero tail. The heap probe observed no allocations or frees during measured reset, block processing or compensation drain. Replay cost grows with the prefix; the test does not put an unbounded seek inside one callback or establish a universal preroll length.

### Switching aligned paths

The [warm switch fixture](../../crates/chassis-runtime/examples/support/warm_switch.rs) replays two prepared stereo compressors to source frame 37. One path has five frames of input delay and twice the drive; the other delays its output to match. Both advance through every block, including an attack at frame 61 while the first path is inaudible. The caller selects the second path over [48, 84) in source frames. Both switches fit inside one 64-frame call.

Single-frame, irregular and 64-frame schedules matched the corresponding slices of two uninterrupted standalone renders through the five-frame drain. A cold second path and a one-frame compensation error each changed the selected samples. Preparing a four-frame target failed without changing the live pair. This is a hard switch between warm histories, not a click-free transition or a transfer of history to a reset replacement.

The heap probe observed no allocation or release inside the paired calls. Each call processes two inserts with two fixed stereo scratch buffers of 64 frames each. Preparation, rejection and teardown occur outside those calls. Replay still costs work proportional to the prefix. Run `cargo test --release --locked -p chassis-runtime --all-features --example embedded_compressor --test realtime_alloc` to include the separate replacement and retirement checks.

### Live parallel merge in a direct embedding

The [allocation fixture](../../crates/chassis-runtime/tests/support/linked_composition/live_latency.rs), enabled by `shared-preparation`, uses caller-owned SPSC lanes to replace one active branch and its dry delay together. The old plan keeps processing while a worker is late. The caller prepares a newer activation with a different reported latency, installs both branches at the next block boundary, and discards the now-stale worker result. The upstream gain instance is not replaced: timed steps and their committed values carry across the edit.

Both stereo outputs match a sample oracle and all four measured callbacks allocate and free nothing. The displaced, stale and final plans are destroyed on the control thread. A disposable build that kept the old dry compensation failed the oracle. This fixture resets both delay histories at the switch; it does not demonstrate gapless replacement, an arbitrary graph, or general plan scheduling.

### Active state-save evidence

[Parameters/state](parameters-state.md#complete-clap-state-publication) owns the complete-generation save/publication contract, including resource-epoch gating and in-flight DSP completion. Evidence exists at three levels:

1. direct publication unit tests;
2. Loom atomic models;
3. actual-entry CLAP host tests that pause DSP before endpoint publication: scalar save sees both old or both new endpoints, and a complete custom-state load saves its accepted replacement without contamination by old DSP completion.

The [REAPER smoke](#reaper-786-smoke--2026-11-30) saves a real project during playback and checks its saved state and reopened audio. It complements the in-process publication interleavings; it does not force a save at a specific point in a callback.

### Bounded CLAP product controls and M2 exit — 2026-11-13

The [actual-entry tests](../../crates/chassis-clap/tests/host_product_controls.rs) exercise gesture closure under refusal and saturation, stale notification bounds, state replacement, host echo suppression, edits during DSP, thread migration, reentrancy and controller failure. The [M2 runs](https://github.com/nijaru/chassis/actions/runs/43369662328) established the bounded protocol at `4891932`. Deliberately blocking host fixtures check ordering, not realtime costs.

### CLAP control delivery after dynamic loading — 2026-11-29

The per-instance native offer marker replaces the original Rust TLS guard. To isolate loader effects, a native macOS arm64 C host started two pthreads **before** `dlopen` of a release conformance dylib built with Rust 1.98.0 and a disposable controller. The host activated at 48 kHz, queued one discrete trim edit, then ran a one-frame f32 callback with stereo main and sidechain, preallocated buffers and an accepting sink. It stopped the first worker, submitted a second edit, and ran the next callback on the second worker. The macOS system malloc logger counted allocation and free events during `process` only. Both callbacks returned Continue and delivered Begin/Value/End in order. The original `fedd286` TLS build made **one allocation on each worker's first offer**; the native-marker build made **zero allocations and zero frees** on both. This is system-heap evidence for that native host scenario, not a general DAW or cross-platform allocator guarantee.

### Prepared-resource shutdown and M3 exit — 2026-11-30

Run `bash .github/scripts/check-prepared-unload.sh` with a native C compiler and Rust toolchain (CI uses Rust 1.98.0). The [probe](../../crates/chassis-runtime/examples/prepared-unload/probe.rs) is a release `cdylib` using the public shared-preparation API. A [native C host](../../crates/chassis-runtime/examples/prepared-unload/host.c) loads it and runs control work on a host-owned thread. A separate audio thread adopts a replacement in a real stereo block and exits. Control leaves the displaced object unread in the return lane, destroys the activation while a worker is blocked, then lets the worker finish. The closed publisher returns the late object. Drop witnesses require destruction of the active, late, and unread objects on the control thread, in that order. The host joins that thread before closing the loader reference. A failed probe exits without releasing the fixture. A disposable mutation that leaked the late object failed this fence before loader release.

Linux (arm64, Debian Bookworm with Rust 1.100.1 locally) performed two actual load/shutdown/unload cycles in one process. Each cycle checks that `RTLD_NOLOAD` first sees and then no longer sees the image; the second load checks that module state starts fresh. On macOS 26.7.3 arm64 with Rust 1.98.0, the default build passed the worker/result fence but dyld retained the image after `dlclose`. The binary contains Mach-O thread-local descriptors from statically linked Rust `std`, consistent with [dyld's unload policy](https://github.com/apple-oss-distributions/dyld/blob/fd8d0c4d52320ebf64db34f3cb280310d905c5ae/common/MachOAnalyzer.cpp#L2829-L2847). A second macOS build linked the same toolchain's `std` dylib separately and passed both actual unload cycles. That linkage is for qualification only; the default macOS artifact is not claimed to unmap.

The [exclusive](../../crates/chassis-runtime/tests/support/live_table.rs), [shared](../../crates/chassis-runtime/tests/support/live_table/shared.rs) and [persisted](../../crates/chassis-runtime/tests/support/persisted_table.rs) tests cover adoption, stale results, state/resource pairing and off-audio retirement. M3 covers direct embedding, not shared persisted swaps, Windows unload or a CLAP export with background workers.

## Standalone DSP qualification

Assess each algorithm through its public sample or block API without a component or plug-in. The [M4 baseline](sdk-baseline.md) covers component authoring and deployment, not the standalone numerical library. The adapter benchmark below cannot establish kernel performance.

- **Numerics:** check independent references or analytical properties, not just agreement between two calls to the same kernel. State the domain, arithmetic precision, tolerances and their rationale. Cover boundaries, long decays, silence, tiny signals and exceptional inputs according to the contract. Compare whole and split streams, reset and independent histories where applicable.
- **Realtime bounds:** identify setup, first use, steady state, rejection, reset and teardown. Check heap activity separately from work bounds, waiting and resource retirement. Distinguish the checks that apply to streaming APIs from those for whole-file tools.
- **Performance:** verify outputs before timing. Measure small blocks and sustained throughput separately. Report the revision, machine, compiler, profile, features, inputs, block sizes, timed region, repetitions and variation. Label batch averages as such. Record clock overhead for individual calls; neither measure proves a live deadline. Compare changes on matched workloads with interleaved runs. Keep timing thresholds off uncontrolled CI machines.
- **Portability:** scope results to tested targets and enabled implementations. Compare optimized paths with a reference and record changes in error, storage and latency alongside speed. Do not infer a cross-platform result from one CPU.

### Isolated core consumers

Run `RUSTUP_TOOLCHAIN=1.98.0 python3 .github/scripts/check-external-core.py` from the checkout root. The [script](../../.github/scripts/check-external-core.py) copies each example from committed HEAD into a separate temporary Cargo project. Cargo metadata must show exactly the consumer and its expected SDK packages from that local Git revision. The first two projects each require one package; the [offline application](#independent-offline-application) requires both. Each release run uses the resulting lockfile. This catches accidental dependencies that workspace feature selection or dev-dependencies can hide.

At `9145b30` on macOS arm64 with Rust 1.98.0, a clean depth-one checkout passed both checks:

- The [linked compressor](../../crates/chassis-dsp/examples/linked_compressor.rs) resolved only default `chassis-dsp`. Blocks of 64, 128, 96, 256 and 177 frames matched individual stereo frames bit for bit. The [threshold edit](#compressor-threshold-edits) at frame 241 split the third block. Final reduction was 4.127663 dB, within 1e−11 dB of the unrounded analytical value.
- The [embedded gain](../../crates/chassis-runtime/examples/embedded_gain.rs) resolved only `chassis-runtime` and passed render and state recall.

In disposable clones, adding a normal dependency on `chassis-time` failed metadata admission and changing the expected reduction failed the release run. Both exited nonzero. Temporary consumers were removed on success and failure. The 350 default core tests and ten release dynamics tests passed locally, as did formatting, all-feature workspace Clippy, Ruff and Arbitre (without ShellCheck). No hosted run or performance claim follows from these checks.

### Sample peak and RMS baseline

At `e57caa2`, Apple M3 Max, macOS 26.7.5 arm64, AC power, Rust 1.98.0, default features and Cargo bench profile, no core pinning:

```sh
cargo +1.98.0 test --release --locked -p chassis-dsp --test meter
cargo +1.98.0 bench --locked -p chassis-dsp --bench meter -- --verify-only
cargo +1.98.0 bench --locked -p chassis-dsp --bench meter
```

All nine [meter tests](../../crates/chassis-dsp/tests/meter.rs) passed. The heap probe observed no allocation or release during construction, uneven and empty blocks, reads, non-finite input, reset and reuse with the smallest subnormal for both input types. The [meters](measurement.md) have fixed scalar storage, linear observation work and constant-time reads and reset.

The [harness](../../crates/chassis-dsp/benches/meter.rs) compared both meters bitwise with whole-slice results for 32, 127, 128, 512 and 2,048 sample blocks over 65,536 samples, including a short final block at 127. Inputs were silence, repeated [0.5, −0.25, 0.125, −1] (peak 1, RMS √(85/256)) and a rising ramp i/N for i = 1…N. The ramp forces rescaling at every new maximum. RMS differed from the closed-form sum-of-squares reference by 2.22e−16 for both input types. The 64ε absolute regression tolerance allows rounding through repeated rescaling on this unit-range fixture; it is not a general error bound.

Six runs, nine batches each. Each batch started empty, timed the block loop and checked the result after timing. Values are median [range] of run medians in **ns/sample**, rounded to three decimals. The 127-sample case runs only in preflight.

| Input and operation | f32, 32 | f64, 32 | f32, 2,048 | f64, 2,048 |
| --- | ---: | ---: | ---: | ---: |
| Ordinary peak | 0.428 [0.427–0.528] | 0.419 [0.418–0.429] | 0.413 [0.409–0.419] | 0.411 [0.409–0.411] |
| Ordinary RMS | 6.040 [5.959–6.310] | 5.949 [5.933–6.039] | 5.941 [5.933–6.021] | 5.933 [5.933–5.971] |
| Silent RMS | 1.476 [1.476–1.480] | 1.493 [1.478–3.237] | 1.356 [1.352–1.383] | 1.354 [1.351–1.383] |
| Rising RMS | 8.122 [8.080–8.198] | 8.034 [8.013–8.212] | 8.088 [8.085–8.181] | 8.043 [8.023–8.126] |

Separate batches of 65,536 reads on populated meters took 0.396 [0.395–0.404] ns/read for peak and 0.865 [0.863–0.914] for RMS, including barriers and loop overhead (identity control 0.352 [0.351–0.359]). These are throughput figures, not isolated call latencies. A separate instrumented observation pass saw a maximum of 28 µs; empty clock p50/p99 were 0/42 ns, too coarse to resolve many small peak calls. No deadline or cross-platform claim. Keep the scaled RMS arithmetic: the input-dependent costs alone do not justify losing range or compensation.

Linux CI runs correctness preflight only. Locally, all 65 release all-feature DSP tests, 533 default and 557 all-feature workspace tests passed, along with EQ, compressor and stereo layout preflights, formatting, warning-denied workspace Clippy and Arbitre without ShellCheck.

### Inter-sample peak baseline

At `0750db7`, Apple M3 Max, macOS 26.7.5 arm64, AC power, Rust 1.98.0, default features and Cargo bench profile, no core pinning:

```sh
cargo +1.98.0 test --release --locked -p chassis-dsp --test true_peak
cargo +1.98.0 bench --locked -p chassis-dsp --bench true_peak -- --verify-only
cargo +1.98.0 bench --locked -p chassis-dsp --bench true_peak
```

All seven [reference tests](../../crates/chassis-dsp/tests/true_peak.rs) passed, including the independent 128× reconstruction, lookahead, non-finite and heap checks. The [benchmark](../../crates/chassis-dsp/benches/true_peak.rs) repeats [0.25, −0.125, −0.25, 0.125] over a 65,536-sample mono stream, replacing the final 66 samples with 64 zeros and two ones. It also checks the final 32 samples as a separate selection. For f32 and exactly widened f64, each block-end peak matched single-sample observation bitwise. The running peak was 1; completion yielded 1.271979500 (rounded), matching the whole-slice estimate bitwise. A fresh silent stream on the same meter completed at zero. The extra 257-sample preflight splits the final pair across blocks.

Six fresh processes, nine batches per configuration. First construction including shared table initialization took 7.83–8.29 µs, outside the steady measurements. The [observation loop](../../crates/chassis-dsp/benches/support/reduction.rs) times only the block traversal and updates; it completes and checks the result after timing. Median [range] of run medians in **ns/mono sample**:

| Block | f32 | f64 |
| ---: | ---: | ---: |
| 32 | 108.65 [108.33–111.79] | 108.46 [108.24–111.52] |
| 128 | 108.67 [108.36–111.73] | 108.31 [107.94–111.61] |
| 512 | 108.61 [108.08–111.83] | 108.15 [107.96–111.33] |
| 2,048 | 108.47 [108.18–111.73] | 108.29 [107.96–110.87] |

Separate batches used 256 meters primed with the short selection outside timing. Including traversal and result stores, `finish_and_reset` took 6.91 [6.85–7.04] µs per meter versus 9.03 [8.63–9.44] ns for discarding history and reading the cleared peak. Discarding misses the final crest. Completion costs about 63 more sample steps, twice the batch-derived cost of observing 32 samples. Never finalize between contiguous blocks.

Empty clock p50/p99 were 0/42 ns (maximum 4,292 ns). The separate instrumented pass reached 282.5 µs for a 2,048-sample f32 call. These measurements establish neither deadlines nor standards conformance. Similar costs across precisions and block sizes justify comparing alternative inner-loop layouts, not attributing the cost to a particular instruction. Keep the [estimator](measurement.md#inter-sample-peak-estimate) unchanged pending a matched trial.

Linux CI runs correctness preflight only. Locally all 65 release all-feature DSP tests, 533 default and 557 all-feature workspace tests passed. The EQ, compressor, meter and stereo layout preflights, timed sample peak/RMS harness, formatting, warning-denied workspace Clippy and Arbitre without ShellCheck also passed.

### Inter-sample peak phase layout trial

At `af5d5b8` on the [baseline](#inter-sample-peak-baseline) M3 Max, macOS 26.7.5 arm64, AC power, Rust 1.98.0, default bench profile and features:

```sh
cargo +1.98.0 test --release --locked -p chassis-dsp --test true_peak
cargo +1.98.0 bench --locked -p chassis-dsp --bench true_peak -- --verify-only
cargo +1.98.0 bench --locked -p chassis-dsp --bench true_peak -- --layout
```

The [benchmark-only comparison](../../crates/chassis-dsp/benches/support/phase_layout.rs) used the production coefficients three ways: seven values per row, eight with the last ignored by the peak reduction (stride only), and eight including the zero sentinel in the reduction (full row). History stores finite samples or zero. A zero-weight lane therefore contributes zero magnitude, never a new interpolation phase. Padding costs 512 bytes per shared table (3,584 to 4,096), not per channel.

Both padded layouts matched all seven phase outputs of the narrow trial bitwise over the baseline streams and 63 padding steps. Running peaks at 257-sample boundaries and completed peaks matched the production meter. Checks included silent reuse, an interior crest, infinity, NaN and reset. The phase trace is disabled during timing. Inspecting the timed arm64 loops with `otool -tvV` showed three two-lane f64 multiplies and adds plus a scalar multiply and add per tap for narrow and stride-only cases. The full row used four two-lane pairs without the scalar remainder. Inspecting the trace instead would be misleading: returning all eight results keeps the unused lane live.

Six processes ran 12 rounds per case with all six orders twice. Each timed observation batch covered 65,536 samples, then completed and checked the result outside timing. Completion batches timed 256 primed meters, including reset and result stores. Columns show medians of run medians in ns/sample (last row ns/completion). Savings use the median of paired round percentages per run, then median [range] across runs, relative to the narrow trial.

| Input / block | Narrow | Stride only | Full row | Full row savings (%) |
| --- | ---: | ---: | ---: | ---: |
| f32 / 32 | 105.59 | 105.37 | 45.24 | 57.28 [57.07–57.43] |
| f32 / 128 | 105.50 | 105.42 | 44.88 | 57.37 [56.87–57.44] |
| f32 / 512 | 105.43 | 105.32 | 44.83 | 57.43 [56.78–57.49] |
| f32 / 2,048 | 105.39 | 105.47 | 44.90 | 57.31 [57.22–57.54] |
| f64 / 32 | 103.71 | 103.89 | 44.40 | 57.16 [57.01–57.32] |
| f64 / 128 | 103.69 | 103.74 | 44.06 | 57.40 [56.94–57.51] |
| f64 / 512 | 103.44 | 104.04 | 44.20 | 57.36 [57.26–57.43] |
| f64 / 2,048 | 103.57 | 104.15 | 44.27 | 57.17 [57.00–57.44] |
| Completion | 6,541 | 6,537 | 2,844 | 56.46 [56.10–56.62] |

Stride alone did not consistently help. The full-row result warrants a separate production comparison, not a speed claim for the unchanged library or other targets. All seven estimator tests, 65 release all-feature DSP tests, both default and all-feature preflights, the normal timed harness, formatting and warning-denied workspace Clippy passed locally.

### Production inter-sample peak kernel

Compared `76ed959` and `0525eb4` on Apple M3 Max, macOS 26.7.5 arm64, AC power, Rust 1.98.0, default features and bench profile, no core pinning. Build the [ordinary benchmark](../../crates/chassis-dsp/benches/true_peak.rs) at each revision with `cargo +1.98.0 bench --locked -p chassis-dsp --bench true_peak --no-run`. Retain each executable separately. Run six pairs without arguments, reversing order each pair. Unlike [the layout trial](#inter-sample-peak-phase-layout-trial), this measures the public meter, not a copy of the loop.

The [baseline protocol](#inter-sample-peak-baseline) uses nine batches of 65,536 samples per configuration and a separate completion pass on 256 primed meters. Values are medians of six run medians in ns/sample (last row ns/completion). Savings are median [range] of the six paired percentages.

| Input / block | Before | After | Savings (%) |
| --- | ---: | ---: | ---: |
| f32 / 32 | 105.20 | 45.32 | 56.73 [56.44–57.87] |
| f32 / 128 | 105.16 | 45.20 | 57.11 [56.20–58.60] |
| f32 / 512 | 105.22 | 45.15 | 57.10 [56.15–57.79] |
| f32 / 2,048 | 105.04 | 45.14 | 57.04 [56.64–57.74] |
| f64 / 32 | 104.93 | 45.61 | 56.49 [56.07–57.02] |
| f64 / 128 | 104.84 | 45.32 | 56.62 [54.73–57.82] |
| f64 / 512 | 104.61 | 45.50 | 56.57 [55.49–56.86] |
| f64 / 2,048 | 104.78 | 45.30 | 56.57 [56.25–57.33] |
| Completion | 6,694 | 2,929 | 56.17 [55.14–56.70] |

Keep the padded row. In the linked `TruePeakMeter::observe_sample`, `otool -tvV` showed four two-lane f64 multiplies and adds per tap instead of three pairs and a scalar remainder. First construction and reset had no consistent gain. The coefficient payload grew from 3,584 to 4,096 shared bytes; both meters occupied 536 bytes per channel on this target. No target-specific code or changed deployment requirements. Do not extrapolate timings to other CPUs, compiler versions or live deadlines.

A disposable release application linked both local Git revisions. It compared running and completed peak bits over 65,536 deterministic samples in f64 and narrowed f32 with signed zeros, subnormals, infinities and NaNs. Blocks of 1, 31, 64, 257 and 2,048 samples included periodic completion and explicit reset. All comparisons matched. The retained preflight checks the zero column and compares the seven original phases against a narrow table. Default and all-feature preflights passed, as did seven release estimator tests (including heap, lookahead and independent accuracy checks), 65 release all-feature DSP tests, 533 default and 557 all-feature workspace tests, both isolated core consumers, formatting and warning-denied workspace Clippy.

### Amplitude conversions

At `d26448c` on macOS arm64 with Rust 1.98.0, [gain tests](../../crates/chassis-dsp/tests/gain.rs) checked known ratios, signed zero, negative magnitudes, infinities, NaN and both ends of the finite range. Selected normal ratios from the smallest normal through 1e308 round-tripped with relative error below 5e−13. −6400 dB produced a subnormal multiplier, −7000 dB zero and +7000 dB infinity. The envelope still rejected unrepresentable settings. Thread-local probes saw no heap activity in the measured conversion loops.

The [compressor example](../../crates/chassis-dsp/examples/linked_compressor.rs) reported 4.127663 dB reduction, falling to 2.503554 dB after 5 ms of silence. The external key case retained 6.065307 dB after 5 ms of silent key. Release checks passed (39 across default DSP library, gain, dynamics, EQ and default DSP doctests), as did compressor, EQ and stereo layout correctness preflights. Workspace tests passed (575 default, 615 all features), along with three isolated core consumer regressions, warning-denied DSP rustdoc, cargo-deny and cargo-machete. Formatting and warning-denied all-feature all-target Clippy passed on 1.98.0 and 1.101.0. No timing claim.

### Fixed FIR band mixes

At `6016b7b` on macOS arm64 with Rust 1.98.0, [mix tests](../../crates/chassis-dsp/tests/fir_mix.rs) compared a direct FIR in 11-frame blocks against a full-block split followed by separate weighting. Seven gain pairs and four responses (1, 3, 3 and 65 taps) covered isolation, equal gains, inversion, mute and unequal signed gains. Absolute differences stayed below 2e-15 across 137 input frames and the complete drain. Mixed taps were bitwise symmetric.

For the 65-tap low-pass, six mixes matched separately combined complex responses at five frequencies within 2e-14. Sign-matched inputs rendered through the split attained the mixed sample peak estimates within 1e-15. A half-weight center with gains 1 and −(1 − 2⁻⁵³) retained the 2⁻⁵⁴ residual that a rounded gain difference alone lost. Opposite maximum finite gains produced representable taps for [0.25, 0.5, 0.25]. Invalid taps, invalid gains and center or side overflow preserved every input bit. Thread-local probes saw no heap traffic on measured mixing and rejection paths.

Focused release FIR, mix, headroom, delay, response, low-pass, preview and corresponding doctests passed 59 checks per mode. All 24 FIR benchmark cases passed verification with default and all features. Workspace totals were 725 default and 765 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### FIR sample peak gain

At `7726ae6` on macOS arm64 with Rust 1.98.0, [headroom tests](../../crates/chassis-dsp/tests/fir_headroom.rs) constructed separate unit-magnitude inputs for the 65-tap Blackman split at cutoff 0.125. The final samples matched the predicted low and high peaks of approximately 1.56718839235 and 2.06722077857 within 1e-15 of the computed gains. The bands recombined to one within 1e-15 on both inputs.

Exhaustive sign patterns matched exact sample gains for eight short dyadic responses, including mute, inversion, asymmetric taps and DC cancellation. With a unit center and two smallest-positive subnormal side taps, the direct gain rounded to one while the complement retained both side magnitudes. Other checks covered compensated summation, finite limits, overflow, agreement with constructor validation and absence of thread-local heap traffic in measured analysis paths.

Release FIR, headroom, delay, response, low-pass, preview and corresponding doctests passed 54 checks per mode. All 24 FIR benchmark cases passed verification with default and all features. Workspace totals were 720 default and 760 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Fixed parallel mixes

At `9833fa9` on macOS arm64 with Rust 1.98.0, [parallel mix tests](../../crates/chassis-dsp/tests/fir_parallel.rs) compared 12 mixes against independent direct filters on 137 inputs through the longer drain. Cases included dry and delayed impulses against a 65-tap low-pass, asymmetric even lengths, negative gains, mute and an equal-power pair. Combined renders in 13-frame blocks agreed within 2e-15 absolute error. At 257 frequencies from DC through Nyquist, the complex error relative to the weighted sum had magnitude below 2e-15.

Subtracting a two-sample delay from a one-sample delay gave zero DC response but attained a sample peak of two for unit-bounded input. An explicit complementary pair matched the specialized mix bit for bit on dyadic data. Tests also covered cancellation of rounded and overflowing products in either order, unchanged output bits after rejection including late overflow, and no observed thread-local heap traffic on measured design and rejection paths.

Release parallel, cascade, band mix, headroom, FIR, crossfade and response tests plus FIR, gain and response doctests passed 67 checks per mode. All 24 FIR benchmark cases passed verification per mode. Workspace totals were 809 default and 849 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Fixed FIR cascades

At `8f8ba23` on macOS arm64 with Rust 1.98.0, [cascade tests](../../crates/chassis-dsp/tests/fir_cascade.rs) compared 257 inputs and both drains against serial direct filters. Cases included a 65-tap Blackman low-pass at 0.125 cycles per sample and a 1.25-sample Lagrange delay in both orders, asymmetric even lengths and scalar gains. Combined renders in 11-frame blocks agreed within 2e-15 absolute error. At 257 frequencies from DC through Nyquist the complex response differed from the product by less than 2e-15 in magnitude of the complex error.

With the same low-pass and a 1.5-sample delay, individual sample gains multiplied to 1.95898549. The combined gain was 1.61569479. A reversed sign-matched input reached it within 1e-15 in both renders. Checks covered identity, mute, shifts, cancellation, unchanged output bits on rejection including overflow at the last tap, and no observed thread-local heap traffic during measured design and rejection paths.

Release cascade, Lagrange, FIR headroom, FIR and response tests plus FIR and response doctests passed 52 checks per mode. All 24 FIR benchmark cases passed verification per mode. Workspace totals were 803 default and 843 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Four-tap Lagrange delay

At `bb96c5e` on macOS arm64 with Rust 1.98.0, [Lagrange tests](../../crates/chassis-dsp/tests/lagrange_delay.rs) checked 1,025 fractions. Reversing the fraction reversed the coefficients bit for bit on that grid. Degree-zero through degree-three moments agreed within 4e-15 absolute error, DC group delay within 1e-15 samples and sample peak gain within 5e-16. At fractions 0.25 and 0.75, quarter-rate group delay matched independent age-weighted sums within 1e-15 samples.

At 1.5 samples of delay, 129 frequencies from DC through Nyquist matched the closed-form complex response within 1e-15. Magnitude exceeded that of a linear tap at every interior grid frequency. Group delay agreed with 1.5 within 1e-12 samples below Nyquist and was undefined at the null. The input [−1, 1, 1, −1] attained the predicted 1.25 peak. Other checks covered integer endpoints, tiny fractions, rejection and absence of thread-local heap traffic on measured paths.

Release Lagrange, fractional tap, FIR headroom, FIR and response tests plus delay, FIR and response doctests passed 56 checks per mode. All 24 FIR benchmark cases passed verification per mode. Workspace totals were 798 default and 838 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Linear fractional delay taps

At `b11955e` on macOS arm64 with Rust 1.98.0, [fractional delay tests](../../crates/chassis-dsp/tests/fractional_delay.rs) compared five taps on a shared seven-sample line with independent direct FIRs. On dyadic inputs the samples agreed exactly apart from signed zero across six block sizes, startup, wraparound and drain. At 67 priming positions, including the drain, five ages and five fractions matched explicit source indexing within 2e-16 absolute error. Other checks covered zero capacity, bitwise endpoint selection, finite extremes, rejected reads, unchanged history and no heap traffic on measured read paths.

A 1.5-sample tap and the parallel FIR [1, 3, 3, 1]/8 had matching phase below Nyquist. At 65 frequencies from DC through Nyquist their magnitudes agreed with cos(πf) and cos³(πf) respectively within 1e-15. At the 64 non-null frequencies their measured group delays agreed with 1.5 samples within 1e-12 and 1e-10 respectively. Both returned undefined delay at Nyquist.

Release fractional delay, delay, FIR and response tests plus corresponding doctests passed 52 checks per mode. Workspace totals were 792 default and 832 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Triangle sweeps

At `8c497de` on macOS arm64 with Rust 1.98.0, [triangle tests](../../crates/chassis-dsp/tests/triangle.rs) checked all four axes and both one-tick neighbors of each. A 4,096-position cycle matched an independently stepped integer height exactly. Every reading stayed in [−1, 1], with opposite values at reflected phases and half-turn offsets.

A linear pan starting at 0.75 turns and advancing by 1/64 turn per frame held for 16 frames after 75 advances, then reversed. Both channels agreed bit for bit with an indexed distance reference across all 194 splits of the 193-frame render. No thread-local heap traffic was observed on measured paths.

Release triangle, quadrature, phase, mono bus and crossfade tests plus phase, stereo and gain doctests passed 33 checks per mode. Workspace totals were 841 default and 881 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Quadrature readout

At `982a165` on macOS arm64 with Rust 1.98.0, [quadrature tests](../../crates/chassis-dsp/tests/quadrature.rs) checked all four axes and both one-tick neighbors of each. Across 4,096 phases visited in 37 cycles, each component agreed with a direct-angle reference within 1e-15. The squared sum stayed within 5e-16 of one, reflection errors stayed below 3e-16 and a quarter turn gave (cosine, −sine) exactly apart from signed zero.

For each of 194 block splits, both channels of a 193-frame render with forward motion, a 32-frame hold and reverse motion agreed with indexed references within 6e-16. No thread-local heap traffic was observed on measured paths.

Release quadrature, phase, mono bus, tone and response tests plus phase, stereo and tone doctests passed 39 checks per mode. Workspace totals were 837 default and 877 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Periodic phase

At `a78810f` on macOS arm64 with Rust 1.98.0, [phase tests](../../crates/chassis-dsp/tests/phase.rs) compared signed rate changes, pauses and wraps against integer positions modulo 1,024. At ±1 Hz and 48 kHz, circular readout error stayed below 3e-14 turns against indexed residues through one million advances per direction. Direct skips matched stored phase every 997 frames and at the final position.

At half a turn, one tick changed the stored position without changing the readout. After 2,048 single-tick advances the reading increased by one f64 spacing. Checks also covered reverse wrap, skips of `u64::MAX` frames, rounding thresholds, rejected rates and unchanged state after invalid resets. A periodic stereo pan matched independently indexed results bit for bit at all 194 splits of a 193-frame render. No thread-local heap traffic was observed on measured paths.

Release phase, mono bus, crossfade, tone and linear ramp tests plus phase, stereo and tone doctests passed 35 checks per mode. Workspace totals were 833 default and 873 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Mono sends

At `dbabfa9` on macOS arm64 with Rust 1.98.0, [mono bus tests](../../crates/chassis-dsp/tests/mono_bus.rs) checked repeated fixed sends into nonzero channels, hard left and right, polarity and moving gains. For linear and equal-power pans, all 134 splits of a 133-frame render agreed with independent scalar sums within 5e-16 absolute error. The initial frame was hard left and frame index 128 was hard right.

For a unit source centered on an empty bus, summed channel squares matched 0.5 (linear) and 1 (equal power) within 1e-15. Repeating the send gave per-channel peaks of 1 and √2 respectively within 1e-15. Of 320 combinations of lengths zero through three, eight succeeded and 312 returned the supplied counts without changing either channel’s bits. No thread-local heap traffic was observed on measured paths.

Release mono bus, matrix, stereo, block mix, crossfade and linear ramp tests plus stereo, gain and smoothing doctests passed 41 checks per mode. Workspace totals were 827 default and 867 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Fixed stereo matrices

At `5342089` on macOS arm64 with Rust 1.98.0, [stereo matrix tests](../../crates/chassis-dsp/tests/stereo_matrix.rs) checked identity, swap, left polarity inversion, mono averaging and asymmetric rows. Widths −1, 0, 0.5, 1, 1.5 and 2 matched separate mid/side encoding, side scaling and decoding for all 1,024 signed five-bit input pairs per width. All 98 splits of a 97-frame planar render agreed with independent integer sums. Both comparisons ignored the sign of zero.

The rows [0.25, −1.5] and [−0.75, −0.5] attained absolute peaks of 1.75 and 1.25 respectively on unit-bounded inputs. Empty blocks succeeded and unequal lengths in both directions preserved both channels bit for bit. No thread-local heap traffic was observed on measured frame, planar and rejection paths.

Release matrix, stereo, block mix, crossfade and dynamics tests plus stereo, gain and dynamics doctests passed 58 checks per mode. Workspace totals were 821 default and 861 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Audio block mixing

At `7fe5795` on macOS arm64 with Rust 1.98.0, [block mix tests](../../crates/chassis-dsp/tests/block_mix.rs) compared six fixed pairs against scalar references and repeated schedules at all 68 split points of 67 samples. Results matched bit for bit. Moving gains selected the largest finite value and smallest positive subnormal at opposite endpoints, inverted polarity and produced an unclipped sample of two. Empty blocks succeeded. Short and long audio or gain slices left destination bits unchanged.

[Crossfade tests](../../crates/chassis-dsp/tests/crossfade.rs) used the fixed mixer for midpoint energy and peak checks. For both laws, a shared per-frame schedule on two planar channels matched independently scheduled scalar results bit for bit across all 134 splits of 133 frames. Update 128 selected the incoming source. No thread-local heap traffic was observed on measured paths.

Release block mix, crossfade, linear ramp, gain, stereo and parallel FIR tests plus gain, smoothing and stereo doctests passed 42 checks per mode. Workspace totals were 814 default and 854 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Crossfade gains

At `1b0b35c` on macOS arm64 with Rust 1.98.0, [crossfade tests](../../crates/chassis-dsp/tests/crossfade.rs) checked both laws at 4,097 positions. Gains were monotonic, reversing position swapped the pair, linear gains summed to one exactly on the grid and equal-power squared sums stayed within 5e-16 of one. Checks also covered exact endpoints and midpoint, the nearest interior positions, invalid input and no observed thread-local heap traffic.

For unit-RMS identical, inverted and orthogonal bipolar inputs, measured midpoint mean squares agreed within 1e-15 with 1, 0 and 0.5 for linear gains and 2, 0 and 1 for equal power. The orthogonal equal-power mix still peaked at √2 within 1e-15. For each law all 134 split points of a 133-frame stereo render matched the independently scheduled reference bit for bit. Update 128 selected the incoming source exactly.

Release crossfade, ramp, correlation, gain and stereo tests plus smoothing and gain doctests passed 37 checks per mode. Workspace totals were 786 default and 826 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Live linear ramps

At `512d4b5` on macOS arm64 with Rust 1.98.0, [live ramp tests](../../crates/chassis-dsp/tests/linear_ramp.rs) checked every update of transitions from −3 to 7 lasting 1 through 257 frames. All 33,153 updates matched direct skips bit for bit and agreed with integer-weighted references within 1e-15 absolute error. A unity-to-zero fade over u64::MAX frames retained a penultimate value of 2⁻⁶⁴ and returned exact zero on the final update.

All 138 split points of a 137-frame stereo render matched the reference on both channels, reaching silence on update 128 and holding it. Other checks covered zero and one frame, interruption, reversal, equal endpoints, signed zero, opposite maximum finite values, rejected edits and no thread-local heap traffic on measured paths.

Release linear ramp, smoothing, gain and stereo tests plus smoothing and gain doctests passed 33 checks per mode. Workspace totals were 781 default and 821 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Live control smoothing

At `0e0966c` on macOS arm64 with Rust 1.98.0, [smoother tests](../../crates/chassis-dsp/tests/smooth.rs) compared 8,192 successive updates from −0.5 toward 1.5 with the elapsed-time exponential at six rates from 1,000 to 768,000 Hz and three time constants (0.5, 10 and 60,000 ms). Absolute error stayed below 5e-14. A 10 ms attack followed by 20 ms release agreed with the compressor’s reduction within 1e-13 dB over 480 and 960 frames respectively at 48 kHz.

A linked stereo gain changed target after 73 frames. All 258 split points of the 257-frame render matched both reference channels bit for bit, and the final samples agreed with the interrupted exponential within 1e-14. Other checks covered immediate steps, reset, opposite finite extremes, invalid inputs and retry. Thread-local probes detected no heap traffic on measured stereo and rejection paths.

Release smoother, gain, dynamics and stereo tests plus smoother, gain and dynamics doctests passed 57 checks per mode. The compressor benchmark passed 24 partition checks per mode without timing claims. Workspace totals were 774 default and 814 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### High-pass constant input priming

At `57fffbb` on macOS arm64 with Rust 1.98.0, [high-pass tests](../../crates/chassis-dsp/tests/high_pass.rs) fed a 5 Hz high-pass at 48 kHz into a compressor key (−24 dB threshold, 4:1, immediate attack and release). Priming at 0.25 and continuing that level gave zero key and unity gain for 128 frames. After silent reset the same input produced a key above 0.22 throughout and more than 8 dB reduction at frame 128.

For three cutoffs, 512 samples after a step from −0.25 to 0.5 agreed with geometric decay within 1e-13. All 130 split points of a 129-frame dyadic signal with a 0.5 offset matched the unbiased scalar reference bit for bit. Other checks covered maximum finite and subnormal levels, replacement of active history, unchanged response, invalid levels, retry and no thread-local heap traffic on measured priming paths.

Release high-pass, EQ, dynamics and centered level tests plus EQ and dynamics doctests passed 60 checks per mode. Workspace totals were 767 default and 807 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Prepared high-pass response

At `f406a6f` on macOS arm64 with Rust 1.98.0, [high-pass tests](../../crates/chassis-dsp/tests/high_pass.rs) compared queries with the prewarped reference and the settled biased tones from the [processing checks](#first-order-high-pass). Complex reference errors and absolute predicted sample errors stayed below 2e-12. At 5 Hz and 48 kHz, six queries agreed with a 65,536-frame impulse measurement within 1e-12. The DC query returned zero even though the first 128 impulse samples suggested gain above 0.9.

For cutoff 2⁻⁵⁶ and the representable frequency immediately below 0.5, the expected rounded poles are 1 − 2⁻⁵³ and −1 + 3 × 2⁻⁵³. Across five query distances per endpoint, the complex results matched the independent cotangent reference for those poles within 5e-16. At each requested cutoff the complex distance from the ideal 0.5 + 0.5i exceeded 0.01. This is coefficient rounding, not a uniform response error bound.

At five cutoffs, 1,025 samples per filter interleaved with queries matched unqueried clones bit for bit. Checks included invalid frequencies, exact endpoints and thread-local heap probes with no observed heap traffic. Release high-pass, EQ, response and centered level tests plus EQ doctests passed 34 checks per mode. Workspace totals were 762 default and 802 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### First-order high-pass

At `495412c` on macOS arm64 with Rust 1.98.0, [high-pass tests](../../crates/chassis-dsp/tests/high_pass.rs) compared 8,192 step samples per cutoff against geometric decay at six cutoffs from 1e-8 to 0.499 cycles/sample. At six cutoff bins from 1 to 2,047 in a 4,096-frame period, biased cosine outputs after six warmup periods matched the prewarped analog response within 2e-12 absolute sample error. The checks included DC, the cutoff and Nyquist.

At 5 Hz and 48 kHz a 128-sample impulse capture still indicated DC gain above 0.9. With 65,536 samples the measured DC magnitude was below 1e-12, and the complex responses at cutoff and Nyquist were within 1e-12 of 0.5 + 0.5i and unity respectively.

All 258 split points of a 257-frame signal matched scalar processing bit for bit through reset, cloning, empty blocks and 11-frame chunks. Other checks exercised invalid cutoffs, representable poles near both endpoints and reset after NaN. Thread-local probes detected no heap traffic on the measured paths.

Release high-pass, EQ, response and centered level tests plus EQ doctests passed 31 checks per mode. Workspace totals were 759 default and 799 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Mean and centered RMS

At `30ae6c5` on macOS arm64 with Rust 1.98.0, [centered level tests](../../crates/chassis-dsp/tests/centered.rs) measured 4,096 repetitions of adjacent f64 pairs in both orders at 2⁻⁹⁰⁰, 1 and 2⁹⁰⁰. Centered RMS divided by sample spacing agreed with 0.5 within 1e-15 even though the reported mean rounded to an endpoint. Three copies of −0.1 reproduced that mean exactly after correcting the division residual.

For 257 integer offsets on a bias of 2⁵⁰, centered RMS agreed within 3e-14 with a two-pass reference computed before adding the bias. All 258 split points matched both one-shot results bit for bit. Tests also covered constant signals, opposite extremes, cancellation, mono fold-down, reset, retry and the 2⁵³ count limit. Thread-local probes detected no heap traffic on measured paths.

Release DSP unit tests, centered level, meter, stereo and correlation tests and meter doctests passed 41 checks by default and 43 with all features. Workspace totals were 753 default and 793 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Mid-side stereo

At `0d01be2` on macOS arm64 with Rust 1.98.0, [stereo tests](../../crates/chassis-dsp/tests/stereo.rs) used all 1,024 signed five-bit input pairs in one block. Mono sample peak and combined energy matched integer references exactly, and mono RMS agreed within 1e-15. All 98 split points of a 97-frame signal matched frame encoding bit for bit. Decoding in seven-frame blocks recovered both channels within f64::EPSILON absolute error on that signal.

Other checks covered polarity, single-channel inputs, side mute and inversion, maximum finite and smallest subnormal midpoints, loss of a quiet channel, decode overflow and unchanged buffers on length errors. Thread-local probes detected no heap traffic on measured paths.

Release stereo, dynamics and correlation tests plus stereo and dynamics doctests passed 42 checks per mode. The stereo layout benchmark passed verification in both modes, without timing claims. Workspace totals were 744 default and 784 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Bounded lag search

At `8274291` on macOS arm64 with Rust 1.98.0, [lag tests](../../crates/chassis-dsp/tests/lag.rs) compared all 2,048 pairs of five- and six-sample bipolar captures at minimum overlaps of 2, 4 and 5. An independent reference enumerated index pairs, summed integer products and sorted scores. All 6,144 full signed-range searches agreed on lag, overlap, signed score and runner-up magnitude.

Other cases covered both lag directions, inversion, restricted ranges, a perfect one-pair edge match, ties, silence, defined zero, mixed precision, maximum finite and smallest subnormal inputs, impossible ranges and invalid samples outside the overlap. Thread-local probes detected no heap traffic on measured success and rejection paths.

Release lag, alignment, correlation and response tests plus response doctests passed 33 checks per feature mode. Workspace totals were 738 default and 778 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Zero-lag correlation

At `c17bf58` on macOS arm64 with Rust 1.98.0, [correlation tests](../../crates/chassis-dsp/tests/correlation.rs) matched scaled, inverted and orthogonal references exactly. DC was preserved (no mean removal), and streams 500 orders of magnitude apart in level, including `f64::MAX` and the smallest subnormal, still measured direction exactly. Block partitions of 211 pairs at sizes 1, 2, 3, 7, 64 and 211 matched the one-shot result bit for bit, including a late peak that rescaled earlier sums. Empty and silent one-shot inputs gave undefined readings. Unequal and non-finite blocks were rejected without changing the reading; a corrected retry then accumulated. Sum and difference energies satisfied `E(x+y) + E(x-y) = 2(E_x + E_y)` and the cross-term identity to 1e-14. Thread-local probes saw no heap traffic on measured paths.

Focused release correlation, response, FIR, mix, headroom, delay, low-pass, preview and response doctests passed 56 checks per mode. All 24 FIR benchmark cases passed verification with default and all features. Workspace totals were 732 default and 772 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Adjacent FIR outputs

Compared `d0d9bed` (scalar) with `caae6db` (four adjacent outputs) using the [same benchmark and environment](#direct-fir-processing-cost). Build each revision with `cargo +1.98.0 bench --locked -p chassis-dsp --bench fir -- --verify-only` and retain each resulting bench executable separately. Run six pairs without arguments, alternating which executable runs first. Each cell below reports ns per mono input frame at 128-frame blocks: median of the six batch medians (range of those medians).

| Path | Taps | Scalar | Grouped |
| --- | ---: | ---: | ---: |
| Direct | 33 | 28.23 (27.03–28.97) | 14.84 (14.61–15.69) |
| Split | 33 | 28.29 (28.02–28.41) | 15.26 (15.02–15.51) |
| Direct | 65 | 58.43 (56.84–59.12) | 30.22 (29.50–30.76) |
| Split | 65 | 58.39 (57.75–59.08) | 30.90 (30.69–31.63) |
| Direct | 129 | 116.80 (115.72–117.32) | 61.33 (60.29–64.75) |
| Split | 129 | 116.71 (115.95–118.42) | 63.61 (62.67–64.25) |

Across both paths, three tap counts and blocks of 32, 128, 512 and 2,048 frames, the ratio of scalar to grouped medians ranged from 1.81 to 1.94. The largest grouped run median was below the smallest scalar run median for each matched case. This supports keeping the change on the measured workload. It does not predict other CPUs, individual call deadlines or whole-application speedups.

A separate short-block check used the same harness with 8,192 frames, blocks of 1, 2, 4 and 8, and three runs per binary compiled with Rust 1.98.0 `-O`. Staging the high band even for a one-frame 33-tap split raised median cost from 29.68 to 34.38 ns/frame. Keeping blocks under four frames on the scalar split path gave 28.83 versus 29.30 ns/frame for its paired baseline. These exploratory numbers are separate from the Cargo bench matrix.

[Block tests](../../crates/chassis-dsp/tests/fir.rs) matched sequential sample bits for direct and split outputs across 12 block sizes from 1 to 512, three priming lengths, wrapped histories, cancellation, asymmetric direct filters and drain. Thread-local probes saw no heap activity in the measured paths. Release FIR, delay, response, low-pass, preview and corresponding doctests passed 48 checks per feature mode. All 24 benchmark partitions passed verification in both modes, without CI timing thresholds.

Workspace totals were 714 default and 754 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Direct FIR processing cost

At `b7b3dea`, Apple M3 Max, macOS 26.7.5 arm64, AC power, no core pinning, Rust 1.98.0, default features and Cargo bench profile:

```sh
cargo +1.98.0 bench --locked -p chassis-dsp --bench fir -- --verify-only
for run in 1 2 3 4 5; do cargo +1.98.0 bench --locked -p chassis-dsp --bench fir; done
```

The [benchmark](../../crates/chassis-dsp/benches/fir.rs) processes 65,536 mono f64 frames of deterministic noise through a Blackman low-pass at 0.125 cycles/sample. Each pass starts primed with the suffix of the same period and advances continuously across blocks. The reference scatters weighted inputs forward and wraps the tail to the start. Both the low output and the high output (delayed input minus reference) must agree within 3e-15 absolute error per frame.

The [harness](../../crates/chassis-dsp/benches/support/mod.rs) copies dry input, clones prepared state and initializes output storage before timing. Batch times include block iteration, dispatch, in-place processing and, for splits, high-band slicing, writes and cursor advancement. Checks consume all outputs after timing. A separate per-call pass does not contribute to batch times. Neither pass measures seeking, preview setup or heap activity.

Each run takes the median of nine batches per case, reversing case order each round. Values are ns per input frame: median of five run medians (minimum–maximum of those medians), not individual call latencies.

| Taps | Block | Direct | Split |
| ---: | ---: | ---: | ---: |
| 33 | 32 | 27.60 (27.47–28.19) | 28.14 (27.49–28.16) |
| 33 | 128 | 27.71 (27.45–28.40) | 28.08 (27.54–28.39) |
| 33 | 512 | 27.87 (27.43–28.13) | 27.58 (27.33–27.85) |
| 33 | 2048 | 27.68 (27.51–28.28) | 27.94 (27.40–28.60) |
| 65 | 32 | 57.58 (56.17–58.31) | 57.96 (56.68–58.40) |
| 65 | 128 | 57.73 (57.23–58.49) | 58.06 (57.13–58.43) |
| 65 | 512 | 57.52 (57.31–58.64) | 57.55 (56.92–58.55) |
| 65 | 2048 | 57.41 (56.49–58.49) | 57.26 (57.05–58.16) |
| 129 | 32 | 115.22 (114.24–116.03) | 114.39 (113.75–115.75) |
| 129 | 128 | 114.63 (113.37–115.35) | 114.97 (114.58–116.68) |
| 129 | 512 | 114.11 (113.89–116.14) | 114.88 (114.02–116.01) |
| 129 | 2048 | 114.44 (114.27–116.01) | 115.37 (114.58–116.12) |

At 128 frames, increasing the split from 65 to 129 taps cost 1.98× as much per frame. Direct and split ranges overlap at every matched setting. No consistent block-size advantage or separate split bottleneck emerged. These steady-state timings do not establish callback deadlines. Investigate the shared convolution before changing band output handling. Independent adjacent outputs could overlap work without reordering the compensated sum within each frame; the measurements do not establish a speedup.

All 24 FIR cases passed verification with default and all features. The CI verification command also passed for EQ, compressor, meter, true peak and stereo layout. Separate release delay, FIR and preview tests passed 20 checks including heap probes. Workspace totals were 713 default and 753 all features. Formatting and warning-denied all-target all-feature Clippy passed on Rust 1.98.0 and 1.101.0, as did cargo-deny and cargo-machete. Arbitre passed; ShellCheck was unavailable.

### Priming with trailing silence

At `835d1f8` on macOS arm64 with Rust 1.98.0, [packed delay tests](../../crates/chassis-dsp/tests/delay.rs) and [FIR tests](../../crates/chassis-dsp/tests/fir.rs) compared priming against explicit silent frames from zero through one beyond the drain bound. For `usize::MAX`, the reference stopped one frame beyond full drain. Tests replaced unrelated state at delays 0, 1, 3 and 7 and with 1- and 5-tap filters. Taps and subsequent frames matched; direct and complementary filter outputs agreed bitwise. Thread-local probes observed no heap activity during measured priming and processing.

The [preview](../../crates/chassis-dsp/examples/fir_preview.rs) removed its 2D-value scratch buffer and retained all 3,642 crop comparisons. It ran in release mode with default and all features. Focused release example, delay, FIR, low-pass and response tests plus corresponding doctests passed 47 checks per mode. Workspace totals were 713 default and 753 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Source-aligned FIR previews

At `5b70970` on macOS arm64 with Rust 1.98.0, run `cargo test --release --locked -p chassis-dsp --example fir_preview`. The [example tests](../../crates/chassis-dsp/examples/fir_preview.rs) covered every half-open interval of sources of length 0, 1, 7, 8, 9, 17 and 41 with 1-, 3- and 17-tap splits. Across 3,642 cases, both bands matched aligned crops of continuous processing bitwise, including starts during drain. Reconstruction error stayed below 3e-16 absolute on those signals.

Impulses immediately outside the selection affected its first and last frames as expected for partitions of 1, 3 and 8 frames. Empty and rejected calls preserved history and caller storage. Thread-local probes observed no heap activity during the measured partition, drain, empty and rejected calls.

The example ran in release mode with default and all features. Focused release example, delay, FIR, low-pass and response tests plus corresponding doctests passed 44 checks per mode. Workspace totals were 710 default and 750 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Finite history priming

At `2dbb9be` on macOS arm64 with Rust 1.98.0, [delay tests](../../crates/chassis-dsp/tests/delay.rs) replaced wrapped stereo history at delays 0, 1, 4 and 17. Tests checked every tap and output against source positions through two more wraps, including empty, short and overlong prefixes and reset.

[FIR tests](../../crates/chassis-dsp/tests/fir.rs) resumed at all 174 boundaries of a 173-sample source after unrelated input. A four-tap asymmetric FIR on the reversed stream and both bands of separate 1-, 3- and 65-tap splits on the forward stream matched their continuous outputs bit for bit through drain. Thread-local probes saw no heap activity during measured priming and processing. The linear work bound follows from copying the retained suffix and filling only unused slots; no throughput measurement was made.

Release delay, FIR, low-pass and response tests and corresponding doctests passed 41 checks per feature configuration. Workspace totals were 707 default and 747 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Complementary FIR bands

At `904a9b0` on macOS arm64 with Rust 1.98.0, [split tests](../../crates/chassis-dsp/tests/fir.rs) checked 137 inputs plus drain with 5, 17, 65 and 129 taps at cutoff 0.125 cycles/sample. Seven block sizes from 1 to 512 included empty calls between blocks. Each band matched independent forward convolution within 2e-15 absolute error. Their sum matched the delayed input within 3e-16 on that signal.

The 129-tap impulse check compared signed complex responses at DC, 0.0625, 0.125, 0.1875 and Nyquist. Both bands were within 1e-5 of half amplitude at the cutoff. Other checks covered single-tap alignment, invalid coefficients, independent channels, reset, cloning, untouched outputs and bitwise retry after rejected blocks. Thread-local probes saw no heap activity on measured processing, drain, reset and rejection paths.

Release FIR, low-pass, delay and response tests plus corresponding doctests passed 37 checks per feature configuration. Workspace totals were 703 default and 743 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Blackman low-pass

At `5c9eea4` on macOS arm64 with Rust 1.98.0, [design tests](../../crates/chassis-dsp/tests/low_pass.rs) compared 25 length/cutoff pairs with an independent cosine-windowed ideal response. Coefficients agreed within 3e-15. Tests from 5 through 4,097 taps included the smallest positive subnormal cutoff and the f64 immediately below Nyquist. Coefficients were finite and bitwise symmetric; measured DC magnitude was within 5e-16 of unity. Rejected designs preserved caller storage.

At cutoff 0.125 cycles/sample, both 33 and 129 taps measured within 0.0002 of half amplitude at the edge. At 0.140625 cycles/sample the shorter filter exceeded 0.29 magnitude and the longer fell below 0.011. The 129-tap response was within 3e-5 of unity at 0.0625 and below 4e-5 at 0.1875. These are spot checks, not band-wide limits. Group delay at four frequencies matched 16 and 64 samples respectively within 1e-11 samples.

For an impulse at index 11, a 65-tap direct filter processed in seven-frame blocks peaked at index 43, matching the dry path delayed by 32 frames. Thread-local probes saw no heap activity during measured design, rejection or prepared processing.

Release low-pass, FIR, delay and response tests plus corresponding doctests passed 32 checks per feature configuration. Workspace totals were 698 default and 738 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Direct FIR filtering

At `0beed49` on macOS arm64 with Rust 1.98.0, [FIR tests](../../crates/chassis-dsp/tests/fir.rs) compared 97 inputs plus drain against an independent forward scatter. Exact dyadic coefficients at lengths 1, 2, 3, 6, 17, 64 and 111 matched for every block size from one through the drained length. An impulse reproduced unit gain at sample 2 and a half-level echo at 5. The measured complex response matched the analytical sum at six frequencies within 1e-14.

Other cases covered shared and owned coefficients, clone independence, reset, cancellation, mute and invalid inputs at setup. Thread-local probes saw no heap activity during measured processing, draining, reset or borrowed single-tap construction and destruction. These checks do not establish a callback tap budget.

Release FIR, delay and response tests plus corresponding doctests passed 26 checks per feature configuration. Workspace totals were 692 default and 732 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Integer sample delay

At `1fa782f` on macOS arm64 with Rust 1.98.0, [delay tests](../../crates/chassis-dsp/tests/delay.rs) compared each tap and output with the original input at eight delays from 0 through 128, including startup, wraparound and the full drain. Packed stereo f32 frames matched a zero-prefixed reference bitwise at five delays across all block sizes from one through the drained length. Checks covered empty blocks, signed zero, reset, independent clones and capacity overflow. Thread-local probes saw no heap activity during measured processing, taps, reset or zero-delay construction and destruction.

The [serial chain](../../crates/chassis-runtime/examples/serial_chain.rs) rendered its delayed impulse identically under both schedules. The [delayed mix](../../crates/chassis-runtime/examples/support/delayed_mix.rs) retained its independent scatter reference for the direct and echo destinations. The migrated example uses the existing DSP development dependency; the runtime gained no production dependency.

Release delay tests and doctest plus aligned-input, mixed-path and parallel-merge checks passed 37 default and 40 all features. Workspace totals were 686 default and 726 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Blockwise comparison

At `5ccc97c` on macOS arm64 with Rust 1.98.0, [meter tests](../../crates/chassis-dsp/tests/meter.rs) compared every cumulative reading with the matching one-shot prefix across all 128 partitions of eight mixed-precision pairs. Tests included tied peaks, empty blocks, reset and invalid blocks followed by retry. A private boundary test seeded the counter immediately below its limit and checked acceptance of the final pair, rejection of another and an empty read.

The [aligned stream check](../../crates/chassis-runtime/examples/support/aligned_stream.rs) compared one-, three- and four-frame calls with a ten-frame offline reference after skipping three leading frames and draining three. Each aligned chunk matched the reference exactly and the cumulative peak index remained absent. The streaming path retained one scratch block rather than a full output. Thread-local probes saw no heap activity during measured comparison and streaming paths.

Release meter and EQ tests, counter check, meter doctests and aligned-input example tests passed 43 checks per feature configuration. Workspace totals were 681 default and 721 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Render difference

At `c190feb` on macOS arm64 with Rust 1.98.0, the [EQ preview](../../crates/chassis-dsp/examples/eq_preview.rs) compared the selection 64..191 against a 256-frame render. Starting both filters at the selection produced peak difference 0.025021 at source frame 64 and RMS 0.003600. Replaying from the origin in 17-frame blocks gave a numerical null. A separate [EQ regression](../../crates/chassis-dsp/tests/eq.rs) verified zero peak, zero RMS and bitwise equality after reset and repartitioning.

[Meter tests](../../crates/chassis-dsp/tests/meter.rs) checked isolated and sustained errors, tied peaks, gain and polarity changes, signed zeros, mixed precision, invalid inputs and overflow. A single minimum subnormal at index 5 in 16 frames remained detectable even though RMS rounded to zero. Thread-local probes saw no heap activity on measured paths.

Release meter, EQ and gain-fit tests plus meter doctests passed 28 checks per feature configuration. Workspace totals were 677 default and 717 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Constant-gain fit

At `1e2148a` on macOS arm64 with Rust 1.98.0, [fit tests](../../crates/chassis-dsp/tests/gain_fit.rs) located an eight-frame f32 probe at offset 7 in f64 audio. Applied gains −2, 0.25 and 1 were recovered within 1e-15. Opposite errors of magnitude e on two equal samples produced the expected e/2 residual RMS, including 2⁻⁴³ RMS within 1e-6 relative error. No injected error gave zero residual in those exact cases.

Independent examples checked unequal input magnitudes, output during input silence, mute, non-finite data and rejection of unrepresentable gains or residuals. Inversion was exact from the smallest subnormal through f64::MAX at the tested scales. Cases where the peak ratio overflowed or rounded to zero retained representable fits. Thread-local probes saw no heap activity on measured paths.

Release alignment, gain, gain-fit and transfer tests plus gain and tone doctests passed 35 checks per feature configuration. Workspace totals were 672 default and 712 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Probe alignment

At `f14c573` on macOS arm64 with Rust 1.98.0, [alignment tests](../../crates/chassis-dsp/tests/alignment.rs) compared all 4,096 pairs of four-frame bipolar probes and eight-frame bipolar recordings against an independent bit-agreement reference. Offset, signed correlation, runner-up magnitude, ties and absence of a nonzero match agreed.

A seven-frame f32 probe in an f64 recording at offsets 0, 1, 8 and 16 recovered both polarities at gains of 0.1 and 10. Aligned sample reductions matched ±20 dB within 1e-12 dB. Other cases covered a perturbed probe, repeated inverted matches, restricted search, opposite finite scale extremes, silence, orthogonality and invalid samples after a match. Thread-local probes saw no heap activity on measured paths.

Release alignment, response, gain and step tests plus gain and response doctests passed 39 checks per feature configuration. Workspace totals were 667 default and 707 all features. All three isolated core consumers, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Gain reduction from audio

At `b973998` on macOS arm64 with Rust 1.98.0, [gain tests](../../crates/chassis-dsp/tests/gain.rs) checked both polarities, mixed f32/f64 samples, unity, attenuation, boost, signed zeros and non-finite samples. Adjacent magnitudes at 2⁻¹⁰²², 1 and 2¹⁰²³ resolved a reduction within 1e-30 dB of 20 ε / ln(10). Octave references through the largest finite f64 paired with the smallest subnormal agreed within 1e-11 dB. Swapping the nonzero inputs reversed the sign. Thread-local probes saw no heap activity on measured paths.

The [isolated linked example](../../crates/chassis-dsp/examples/linked_compressor.rs) recovered all 721 reduction readings from aligned left-channel samples within 1e-11 dB of a separate detector. Both trajectories closed half the post-edit gap at frame 333 and stayed within 1.25 dB of 3 dB from frame 431 through 480. All three isolated core consumers passed.

Release gain, step and dynamics tests plus gain and response doctests passed 47 checks per feature configuration. Workspace totals were 661 default and 701 all features. Warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Observed settling

At `f66df25` on macOS arm64 with Rust 1.98.0, [step tests](../../crates/chassis-dsp/tests/step.rs) checked the final in-band run for all 36 monotonic [attack and release cases](#step-crossings). The start matched the analytical crossing boundary for the corresponding residual tolerance. Each exact run length qualified and one more required frame did not. Independent captures checked both inclusive edges, zero tolerance, late excursions, short windows and non-finite readings. Thread-local probes saw no heap activity on measured paths.

The [isolated linked compressor](../../crates/chassis-dsp/examples/linked_compressor.rs) stayed within 1.25 dB of 3 dB for the final 50 frames starting at frame 431. Requiring 51 frames returned `NotObserved`. All three isolated core consumers passed.

Release step, response and dynamics tests plus response doctests passed 44 checks per feature configuration. Workspace totals were 657 default and 697 all features. Warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Step crossings

At `25c57b4` on macOS arm64 with Rust 1.98.0, [step tests](../../crates/chassis-dsp/tests/step.rs) checked 36 compressor crossings: attack and release at 1,234.5678 and 48,000 Hz, 0, 3.5 and 10 ms, and 10%, 50% and 90% of the dB gap. Immediate steps crossed at frame one. Finite steps matched the first boundary at or after −ln(1 − fraction) × time in frames. Every capture cut one frame earlier reported no crossing.

Independent trajectories covered reversals, overshoot, equality, invalid samples after a crossing, empty captures and extreme finite endpoints. Thread-local probes saw no heap activity on measured paths. The [isolated linked example](../../crates/chassis-dsp/examples/linked_compressor.rs) first closed half the gap to 3 dB after 333 frames, consistent with 480 × ln(2). All three isolated core consumers passed.

Release step, response and dynamics tests plus response doctests passed 41 checks per feature configuration. Workspace totals were 654 default and 694 all features. Warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Folded harmonics

At `ba46f5a` on macOS arm64 with Rust 1.98.0, [folding tests](../../crates/chassis-dsp/tests/folding.rs) compared 64,584 placements with an independent reflection walk in half-bin units and direct enumeration of competing orders. They covered lengths 3 through 48, every valid carrier, and every order through limits 1, 3, 17 and 96. Additional checks exercised invalid settings, DC, Nyquist, u32 maximum orders and lengths, and next collisions beyond the representable range.

Cubing a unit cosine at bin 10 over 48 samples produced a folded third harmonic at bin 18 with peak 0.25. At bin 12 the third harmonic coincided with the carrier and the combined peak was 1. Complex errors were below 1e-14. THD through order three rejected both requests. Thread-local probes saw no heap activity in measured paths. These checks establish placement and specific synthetic levels, not alias rejection by a processor.

Default and all-feature release builds each passed 54 focused checks across folding, IM3, transfer, harmonics, tone, response, EQ and tone doctests. Workspace totals were 641 default and 681 all features. Three isolated core consumers passed as regressions, as did warning-denied DSP rustdoc, cargo-deny and cargo-machete. Formatting and warning-denied all-target all-feature Clippy passed on Rust 1.98.0 and 1.101.0.

### Two-tone products

At `7e31057` on macOS arm64 with Rust 1.98.0, [IM3 tests](../../crates/chassis-dsp/tests/im3.rs) compared pair admission with an independent enumeration of signed frequency combinations through order three. All 26,212 combinations of lengths 0 through 64 and carrier indices 0 through floor(N/2) + 1 agreed. Separate checks covered u32 limits, folded second- and third-order collisions, and collisions away from the targets.

For inputs of peak amplitudes A and B through x + 0.1x² + cx³ with c = −0.2, the predicted lower and upper peaks are ¾|c|A²B and ¾|c|AB². Tests used bins 17 and 23 over 257 frames and bins 180 and 190 over 480 frames, each with three level and phase combinations. Clean f64 readings were below 1e-14. Absolute errors after processing were below 1e-14 for f64 and 1e-8 for f32 captures. Length mismatch, silence, missing carriers, non-finite samples and overflow were checked separately. Thread-local probes saw no heap activity in the measured paths. These synthetic results are not a calibrated instrument noise floor.

Default and all-feature release builds each passed 49 focused checks across IM3, transfer, harmonics, tone, response, EQ and tone doctests. Workspace totals were 636 default and 676 all features. Three isolated core consumers passed as regressions, as did warning-denied DSP rustdoc, cargo-deny and cargo-machete. Formatting and warning-denied all-target all-feature Clippy passed on Rust 1.98.0 and 1.101.0.

### Paired captures

At `73b6188` on macOS arm64 with Rust 1.98.0, [paired measurements](../../crates/chassis-dsp/tests/transfer.rs) matched an inverted, doubled signal delayed 17 samples within 2e-15 complex error at all 33 nonnegative bins of a 64-frame capture. A separate odd-length mixture measured a gain of three and a phase advance of 0.8 radians within 1e-14 complex error across three starting phases, with DC and unrelated tones present.

Matched-scale quarter-turn and unity ratios were exact from the smallest positive subnormal to maximum finite f64. Cases covered absolute bin overflow and underflow, scale ratios outside the normal range, invalid references, silent output and mixed f32/f64. Thread-local probes saw no heap activity on measured paths. The [settled EQ](../../crates/chassis-dsp/tests/tone.rs) compared the fifth 960-frame input/output pair to the analytical complex response at 600, 1,200 and 2,350 Hz for ±12 dB settings. Absolute complex error was below 1e-11 in all six cases. This warmup is not a general settling bound.

Default and all-feature release builds each passed 44 focused checks across transfer, harmonics, tone, response, EQ and tone doctests. Workspace totals were 631 default and 671 all features. Three isolated core consumers passed as regressions, as did warning-denied DSP rustdoc, cargo-deny and cargo-machete. Formatting and warning-denied all-target all-feature Clippy passed on Rust 1.98.0 and 1.101.0.

### Single-bin measurement

At `be318ae` on macOS arm64 with Rust 1.98.0, [bin tests](../../crates/chassis-dsp/tests/harmonics.rs) compared every nonnegative bin of a delayed f32 impulse for lengths 3 through 33 against the analytical complex coefficient within 1e-15. A 256-frame mixture separated the 0.25-peak fundamental, 0.9 unrelated tone and 0.5 fourth harmonic, including their phases. The complex error for a 1e-10 component next to a unit cosine in 65,537 samples was below 1e-15. This absolute error on a coherent synthetic capture is not a general noise floor.

Checks covered signed DC and Nyquist, odd lengths, silence, invalid bins, non-finite samples and scales from minimum subnormal to maximum finite f64. A second harmonic with an unrepresentable absolute peak returned no bin reading while its THD ratio matched √113 within 1e-14. Thread-local probes observed no heap activity in measured paths.

Default and all-feature release builds each passed 38 focused checks across harmonics, tone, response, EQ and tone doctests. Workspace totals were 625 default and 665 all features. Three isolated core consumers passed as regressions, as did warning-denied DSP rustdoc, cargo-deny and cargo-machete. Formatting and warning-denied all-target all-feature Clippy passed on Rust 1.98.0 and 1.101.0.

### Coherent residual

At `dcdf115` on macOS arm64 with Rust 1.98.0, [residual tests](../../crates/chassis-dsp/tests/harmonics.rs) recovered a 1e-12 RMS ratio within 1e-14 relative error on an eight-sample synthetic signal whose total and fundamental mean squares both rounded to 0.5. An odd 997-frame mixture of a 3e-10 harmonic and a 4e-10 unrelated tone measured 5e-10 within 1e-15 absolute error at three fundamental phases. These constructed cases do not establish an instrument noise floor.

A 0.5-peak tone at bin 111 of 256 with a 0.8 DC offset measured below 1e-14. Adding an alternating ±0.125 component gave the expected 0.125/(0.5/√2) within 1e-14 despite no second harmonic fitting below Nyquist. Tests covered f32 and f64, scale extremes, residuals louder than the fundamental, invalid frequencies and missing fundamentals. Thread-local probes saw no heap activity in the measured paths.

Default and all-feature release builds each passed 34 focused checks across harmonics, tone, response, EQ and tone doctests. Workspace totals were 616 default and 656 all features. Three isolated core consumer regressions, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed. Formatting and warning-denied all-target all-feature Clippy passed on Rust 1.98.0 and 1.101.0.

### Coherent harmonic distortion

At `f784bed` on macOS arm64 with Rust 1.98.0, [harmonic tests](../../crates/chassis-dsp/tests/harmonics.rs) compared fundamental peak and [THD](measurement.md#harmonic-distortion) with closed-form quadratic, cubic and combined distortion. Errors were below 1e-14 at three phases and highest orders 2, 3 and 16. A separate mixture excluded DC and an unrelated tone louder than the fundamental. Including the fundamental’s fourth harmonic raised the ratio from below 1e-14 to 2 within 1e-13.

A 65,537-frame capture at bin 16,383 measured below 1e-14 THD through the second harmonic before distortion and recovered a 1e-10 ratio within 1e-15 after a quadratic edit. These are absolute errors on specific synthetic captures, not a general noise floor. Checks covered f32 and f64 samples, scaling from minimum normal to half the largest finite f64, invalid orders, missing fundamentals and overflow. The [settled EQ check](../../crates/chassis-dsp/tests/tone.rs) matched analytical gain within 1e-11 and measured THD below 1e-11 through order ten at six settings. Thread-local probes observed no heap activity in the measured paths.

Default and all-feature release builds each passed 29 focused checks across harmonics, tone, response, EQ and tone doctests. Workspace totals were 611 default and 651 all features. Three isolated core consumers passed as regressions, as did warning-denied DSP rustdoc, cargo-deny and cargo-machete. Formatting and warning-denied all-target all-feature Clippy passed on Rust 1.98.0 and 1.101.0.

### Coherent test tones

At `445f39f` on macOS arm64 with Rust 1.98.0, [tone tests](../../crates/chassis-dsp/tests/tone.rs) checked 127, 128, 192 and 257 frame captures at peak 0.8. Samples agreed with an independent sine formula within 2e-15 and RMS with peak/√2 within 1e-14. A direct rectangular DFT found complex error below 1e-14 at the target bin and amplitude below 1e-14 at every other nonnegative bin, using 2/N scaling throughout. These are absolute bounds for the tested signals, not a general distortion floor.

Six 170-frame captures at each of three frequencies repeated bitwise across irregular blocks and at the matching phase for a start of `u64::MAX`. A separate check compared the largest u32 capture length and highest valid cycle count against u128 position arithmetic. At 48 kHz, a Q 4 peaking band centered at 1,200 Hz with ±12 dB gain settled for four 960-frame periods. Fifth-period RMS gain at 600, 1,200 and 2,350 Hz matched the prepared magnitude within 1e-11. Thread-local probes observed no heap activity in measured generation and EQ paths. The warmup length is specific to this check.

Default and all-feature release builds each passed 23 focused checks across tone, response, EQ and the tone doctest. Workspace totals were 605 default and 645 all features. Three isolated core consumers passed as regressions, as did warning-denied DSP rustdoc, cargo-deny and cargo-machete. Formatting and warning-denied all-target all-feature Clippy passed on Rust 1.98.0 and 1.101.0.

### Impulse group delay

At `b67a883` on macOS arm64 with Rust 1.98.0, [response tests](../../crates/chassis-dsp/tests/response.rs) measured exactly 65,537 samples of pure delay at five frequencies from DC to Nyquist for the smallest positive subnormal, −1 and the largest finite f64. Symmetric f32 taps with leading silence measured 2.5 samples within 1e-12 away from nulls. A five-sample echo at half amplitude matched the closed-form derivative within 1e-13 samples over 258 frequencies, including −5 samples at Nyquist. Nulls and residuals on either side of the [relative floor](measurement.md#group-delay) were checked at scales from 1e−250 to 1e250.

At 48 kHz, Q 4 and 1,200 Hz, ±12 dB peaking captures matched the prewarped analog center delay within 1e-10 samples at 8,192 taps. Truncation to 16 taps missed by more than one sample in both cases. Thread-local probes saw no heap activity in the measured paths. These offline comparisons establish neither universal tail lengths nor callback timing.

Default and all-feature release builds each passed 19 response and EQ checks including response doctests. Workspace totals were 599 default and 639 all features. Three isolated core consumer regressions, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed. Formatting and warning-denied all-target all-feature Clippy passed on 1.98.0 and 1.101.0.

### Finite impulse response measurement

At `a5f459a` on macOS arm64 with Rust 1.98.0, [EQ tests](../../crates/chassis-dsp/tests/eq.rs) compared 8,192-sample captures with the prepared coefficients and an independent prewarped analog reference. Pairwise complex errors were below 1e-10 at 15 points across three rates. For a separate +12 dB, Q 4 band at 1,200 Hz and 48 kHz, center error exceeded 1 with 16 samples and fell below 1e-10 with 8,192. This is not a universal tail bound.

[Response tests](../../crates/chassis-dsp/tests/response.rs) matched an asymmetric f32 FIR against direct summation within 1e-14 at 258 frequencies. A 1,000,001-sample delay at the representable frequency immediately below Nyquist matched an independent phase calculation within 1e-15. Checks covered exact quadrants, cancellation, empty input, non-finite values and overflow. Thread-local probes observed no heap activity during measured calls. No throughput or callback deadline claim follows.

Default and all-feature builds each passed 13 focused release checks including the response doctest. Workspace totals were 593 default and 633 all features. Three isolated core consumers passed as regressions, as did warning-denied DSP rustdoc, cargo-deny and cargo-machete. Formatting and warning-denied all-target all-feature Clippy passed on Rust 1.98.0 and 1.101.0.

### Prepared EQ response

At `06bdbd3` on macOS arm64 with Rust 1.98.0, [response tests](../../crates/chassis-dsp/tests/eq.rs) compared the complex result with both the prewarped analog prototype and an 8,192-sample impulse transform. Absolute error was below 1e−10 at all 15 ordinary test points. For ±48 dB at 100 kHz and Q of 0.05, 1 and 100, relative complex center error and absolute inverse-product error were below 1e−9 for 1 and 25 kHz centers and below 5e−4 for 1 and 49,999 Hz centers.

For example, at Q 100 and +48 dB the ideal center response is real, but two [fixed rounded coefficient sets](../../crates/chassis-dsp/src/eq.rs) at the edge centers give imaginary components near −0.00720 and +0.00720. Evaluating those exact binary64 inputs independently with 60-digit decimal arithmetic and sine and cosine series gave complex references matched within 1e−9 absolute error. These are fixture bounds, not uniform guarantees. Invalid queries, endpoints, bypass and repeated reads left subsequent sample bits unchanged against an uninterrupted clone. Thread-local probes saw no heap activity on the measured paths.

One unit test, seven integration tests and two EQ doctests passed in release, as did the preview executable and 40 EQ processing partition checks. Workspace totals were 571 default and 611 all features. Warning-denied DSP rustdoc, cargo-deny, cargo-machete and three isolated default-feature consumer regressions passed. Formatting and warning-denied all-feature all-target Clippy passed on 1.98.0 and 1.101.0. The processing preflight measures neither query cost nor callback deadlines.

### Standalone EQ baseline

At `c82cf83`, Apple M3 Max, macOS 26.7.5 arm64, AC power, Rust 1.98.0, default features and Cargo bench profile, no core pinning:

```sh
cargo +1.98.0 test --locked -p chassis-dsp --release --test eq
cargo +1.98.0 run --locked -p chassis-dsp --example eq_preview
cargo +1.98.0 bench --locked -p chassis-dsp --bench eq -- --verify-only
for run in 1 2 3 4 5; do cargo +1.98.0 bench --locked -p chassis-dsp --bench eq; done
```

All five [EQ tests](equalization.md#evidence), the preview and 40 partition checks passed. The [benchmark](../../crates/chassis-dsp/benches/eq.rs) checks every pass bit for bit against one continuous call, including preroll. The independent numerical reference is in the release tests. CI runs only the benchmark preflight.

One mono f64 band at 48 kHz, 6 kHz center, +6 dB, Q 0.7 or 100, with 0 dB bypass as a control. Each batch processes 65,536 frames in consecutive blocks. The inputs are seeded xorshift noise, a unit impulse followed by silence (frames 0–65,535), and silence after that impulse (frames 393,216–458,751, about 8.192–9.557 seconds). A separate Q 100 control starts silent with zero history. Each run alternates case order over nine rounds. Input refill, filter cloning, preroll and verification are outside timing.

Batch times in µs, median of five run medians. Brackets give their range for the matched silence comparison. Call p50/p99 in ns are medians of per-run percentiles from separate individually timed Q 0.7 noise calls.

| Frames/call | Noise Q 0.7 | Early impulse Q 100 | Late Q 100 | Zero history Q 100 | Noise call p50/p99 |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 32 | 167.29 | 185.92 | 175.96 [164.67–186.58] | 177.25 [171.75–190.25] | 83/84 |
| 128 | 165.46 | 177.79 | 178.58 [171.29–181.79] | 177.29 [160.79–181.71] | 292/417 |
| 512 | 166.50 | 172.29 | 170.25 [160.75–181.79] | 172.00 [170.29–179.96] | 1,292/1,750 |
| 2,048 | 170.92 | 172.83 | 175.21 [167.00–186.50] | 173.21 [164.96–178.17] | 5,167/9,709 |

All 65,536 late outputs were subnormal at Q 100 and zero at Q 0.7. The Q 100 zero-history control produced only zeros. The late/control timing difference changed sign across runs at every block size. No consistent slowdown was resolved here. This does not establish when the residual ends or how other CPUs handle it. Keep the recurrence unchanged.

Empty clock pairs measured 0/42 ns p50/p99, as did individual bypass calls on noise. Short calls are quantized. The largest observed call was 112.5 µs on Q 100 noise at 2,048 frames. These are warm in-process measurements, not isolated CPU costs or deadline guarantees.

### Standalone linked compressor baseline

At `ac2cd69`, Apple M3 Max, macOS 26.7.5 arm64, AC power, Rust 1.98.0, default features, Cargo bench profile, no core pinning:

```sh
cargo +1.98.0 test --release --locked -p chassis-dsp --test dynamics
cargo +1.98.0 bench --locked -p chassis-dsp --bench eq --bench compressor -- --verify-only
# Two series of five invocations each
for run in 1 2 3 4 5; do cargo +1.98.0 bench --locked -p chassis-dsp --bench compressor; done
```

Seven [dynamics tests](dynamics.md#evidence), 24 compressor and 40 EQ partition checks passed. The [compressor workload](../../crates/chassis-dsp/benches/compressor.rs) checks both lanes bit for bit against continuous frame calls. During preflight, a quiet frame on cloned processors also checks history after every block. CI runs both preflights without speed thresholds.

At 48 kHz, −18 dBFS, 4:1, 5 ms attack and 100 ms release, each burst lasts 96 frames every 997 frames, alternating dominant channels. The above-threshold and release cases start after one second of `[1, −0.25]`. Below-threshold and silent controls start reset. After 0, 4,800 and 65,536 silent frames, the next quiet frame's gain was 0.211417, 0.564590 and 0.999998 respectively. The full 1.365 s silence window still contained release history. Bypass uses the burst input at 1:1.

The [shared driver](../../crates/chassis-dsp/benches/support/mod.rs) alternates case order over nine rounds per invocation. Each batch processes 65,536 linked f64 frames, excluding setup, cloning, refill and verification. Times in µs are medians of ten run medians; brackets show their range for bursts. The last column gives the median per-run p50 and p99 for individually timed burst calls in a separate pass.

| Frames/call | Bursts | Above | Below | Release | Silence | Bypass | Burst call p50/p99 (ns) |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 32 | 625.73 [563.21–683.96] | 603.56 | 608.60 | 382.15 | 381.02 | 7.52 | 292/417 |
| 128 | 617.42 [556.25–1,104.33] | 598.33 | 598.92 | 376.77 | 376.48 | 1.88 | 1,187/1,500 |
| 512 | 601.46 [563.83–903.42] | 599.52 | 593.23 | 375.94 | 375.69 | 0.46 | 4,666.5/5,687.5 |
| 2,048 | 596.40 [560.04–763.21] | 607.04 | 595.06 | 375.33 | 375.17 | 0.12 | 18,666.5/46,250 |

Silence cost less than nonzero input even during release. Crossing the threshold showed no comparable sustained cost difference. These inputs do not isolate the logarithm or power operation. No detector change follows from this comparison.

The second series was faster (128-frame burst batch median 574 vs 633 µs). Maximum individual call times across all cases were 4.707 ms and 39.375 µs respectively. Empty clock pairs measured 0/42 ns p50/p99 in both series, with maxima of 40.542 µs and 125 ns. Individual bypass calls were at clock resolution. Keep both series: the source of the spikes is unresolved. These wall times do not establish realtime deadlines.

### Standalone spectral baseline

At `a8fc033` on Apple M3 Max, macOS 26.7.5 arm64, AC power, Rust 1.98.0, Cargo bench profile, no core pinning, RustFFT 6.4.1:

```sh
for f in spectral spectral-simd; do
  cargo +1.98.0 test --locked --release -p chassis-dsp --features "$f" --test spectral
  cargo +1.98.0 bench --locked -p chassis-dsp --features "$f" --bench spectral -- --verify-only
done
for pair in 1 2 3; do
  for f in spectral spectral-simd spectral-simd spectral; do
    cargo +1.98.0 bench --locked -p chassis-dsp --features "$f" --bench spectral
  done
done
```

Both configurations passed seven [numerical and lifecycle tests](spectral.md#evidence) and eight [benchmark preflights](../../crates/chassis-dsp/benches/spectral.rs) each. Within each build, every window position and complex bin matched a continuous run, including both padded windows from `finish`. The thread-local allocator detected no allocation or release from first push through finish, including verification. CI runs both preflights without timing gates. This does not require identical floating-point results across planners.

Each batch pushes 65,536 seeded broadband f64 samples into one prepared mono analyzer, producing 256 windows at N=512 or 64 at N=2,048. A final untimed 17 samples force a partial hop. Time `finish` separately, including reset. The visitor passes each borrowed spectrum to `black_box`, without copying bins or computing energies. Planning, workspace allocation and input generation are excluded. Individual pushes use a separate pass.

Batch µs: median of six run medians (nine rounds each), with the range of run medians. Last two columns divide that batch median by input samples and completed windows respectively, portable / SIMD-enabled. These amortized costs include input handling.

| FFT | Push | spectral (µs) | spectral-simd (µs) | ns/sample | µs/window |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 512 | 32 | 515.77 [495.75–523.58] | 325.77 [307.38–336.42] | 7.87 / 4.97 | 2.015 / 1.273 |
| 512 | 128 | 512.52 [486.67–517.54] | 322.46 [320.62–328.17] | 7.82 / 4.92 | 2.002 / 1.260 |
| 512 | 512 | 510.98 [489.17–522.08] | 316.19 [301.21–320.04] | 7.80 / 4.82 | 1.996 / 1.235 |
| 512 | 2,048 | 512.15 [483.79–517.29] | 317.46 [299.83–320.25] | 7.81 / 4.84 | 2.001 / 1.240 |
| 2,048 | 32 | 680.08 [644.08–689.75] | 444.02 [423.38–476.58] | 10.38 / 6.78 | 10.626 / 6.938 |
| 2,048 | 128 | 677.58 [641.08–696.17] | 438.31 [392.25–464.75] | 10.34 / 6.69 | 10.587 / 6.849 |
| 2,048 | 512 | 678.96 [639.62–692.42] | 431.94 [416.50–451.04] | 10.36 / 6.59 | 10.609 / 6.749 |
| 2,048 | 2,048 | 674.12 [645.25–689.21] | 433.90 [402.21–448.08] | 10.29 / 6.62 | 10.533 / 6.780 |

At N=2,048, seven of eight 128-sample pushes complete no window (median 41 ns in both builds; empty clock pair median 0 ns, p99 42 ns). The eighth completes one: median/p99 10.375/11.771 µs portable and 6.521/7.604 µs SIMD-enabled. Two-window finish medians were 21.084 and 13.375 µs. At N=512 a 2,048-sample push completes eight windows, with medians 15.980 and 9.896 µs. Call statistics summarize per-run percentiles, not live deadlines.

The SIMD-enabled configuration reduced median batch time by about 35–38% here. That comparison does not identify dispatched instructions, qualify other targets or justify a default feature change. Push size changed the concentration of work more than the sustained cost.

### Fallible spectral output

At `53f92a9` on macOS arm64 with Rust 1.98.0, the [spectral tests](../../crates/chassis-dsp/tests/spectral.rs) failed each of five successive sink calls in separate runs (FFT size 8, 19 samples). Three hops came from input, one from the partial frame and three final samples from the last overlap. Each run returned the same borrowed error, stopped at the expected edit and output counts, then processed silence from center zero without a manual reset. A separate 97-sample bin edit at FFT size 64 matched the infallible window timings, hop lengths and sample bits for partitions of 1, 17, 32 and 97. The thread-local heap probe observed no allocations or frees during the measured successful and failing operations with nonallocating callbacks.

Both `spectral` and `spectral-simd` passed nine release spectral tests, three preview and audiovisual example tests, three spectral doctests and the eight analyzer preflights from the [baseline](#standalone-spectral-baseline). Workspace tests (552 default, 579 all features), warning-denied DSP rustdoc, cargo-deny and cargo-machete passed. Formatting and warning-denied all-target all-feature Clippy passed on Rust 1.98.0 and 1.101.0. No throughput or realtime deadline measurement was made.

### Planar stereo chain

At `f537224` on Apple M3 Max, macOS 26.7.5 arm64, AC power, Rust 1.98.0, Cargo bench profile, default features, no core pinning:

```sh
cargo +1.98.0 test --locked --release -p chassis-dsp --test eq --test dynamics
cargo +1.98.0 bench --locked -p chassis-dsp --bench stereo_layout -- --verify-only
for run in 1 2 3 4 5 6; do cargo +1.98.0 bench --locked -p chassis-dsp --bench stereo_layout; done
```

The [layout trial](../../crates/chassis-dsp/benches/stereo_layout.rs) starts and ends with two caller-owned f64 slices at 48 kHz. Each channel has independent peaking EQ history (1 kHz, Q 0.7, +6 dB), followed by one linked compressor (−18 dBFS, 4:1, 5 ms attack, 100 ms release). Seeded noise alternates dominant channels in 96-frame bursts every 997 frames. The final 8,192 frames are silence.

- **Direct:** filter each slice in place, then zip them and compress each frame.
- **Packed:** same EQ passes, pack into reusable stereo storage, compress the block and unpack. Both conversions are timed.
- **Fused:** filter and compress one frame at a time in a single loop over both slices.

All 12 preflights matched continuous frame processing bit for bit, including a 13-frame first call and short final call. After every block, the trial inserts an empty call and rejects unequal lengths in both orders, checks rejected buffers and compares two subsequent EQ samples and a quiet detector probe on cloned histories. No Rust allocation or release was detected on the measured thread. The five EQ and seven dynamics release tests passed. CI checks partitions without timing thresholds.

Each run uses all six path orders twice. Setup, input refill and verification are excluded. Every timed pass checks both outputs and final history afterward. Times are µs per 65,536 stereo frames, median of six run medians [range]. Only packing uses extra sample scratch.

| Block | Direct | Packed | Fused | Packed scratch |
| ---: | ---: | ---: | ---: | ---: |
| 32 | 759.92 [754.29–769.65] | 778.67 [773.69–787.73] | 902.65 [896.23–916.69] | 512 B |
| 128 | 884.00 [868.00–902.50] | 920.47 [909.77–928.77] | 894.02 [886.37–915.81] | 2 KiB |
| 512 | 909.96 [892.56–930.46] | 939.31 [931.04–957.50] | 891.48 [885.71–906.23] | 8 KiB |
| 2,048 | 918.16 [912.40–930.73] | 939.92 [928.27–947.79] | 889.68 [883.02–899.81] | 32 KiB |

Packing lost to direct processing in every matched run median. Fusion lost at 32 frames and won at 512 and 2,048. Keep ordinary slices and frame calls for this caller. There is no reason here to mandate conversion, select a universal loop order or add a public buffer type. This does not compare native packed input, timed dry/wet mixing, other precisions, CPUs or callback deadlines.

### Dual-precision embedded compressor

At `9c63144` on macOS arm64, Rust 1.98.0:

```sh
cargo +1.98.0 run --release --locked -p chassis-runtime --example embedded_compressor
cargo +1.98.0 test --release --locked -p chassis-runtime --example embedded_compressor
cargo +1.98.0 test --release --locked -p chassis-dsp -p chassis-runtime --all-features
```

The [example](../../crates/chassis-runtime/examples/embedded_compressor.rs) ran, all 11 example tests passed and the all-feature release suite passed 355 tests. In-place f32 and f64 output matched direct processing of the caller's actual samples at block sizes 1, 17, 31 and 64. Asymmetric peaks during dry intervals affected later wet output. Reset and reactivation cleared detector history while retaining the completed mix.

The [separate-buffer ramp](../../crates/chassis-runtime/examples/support/compressor_ramp.rs) drives the detector with a dry peak immediately before a 64-frame rise. Both lanes matched direct f64 detection and mixing with one final conversion across irregular partitions. Rounding the wet signal before blending changed at least one f32 result. Heap probes detected no allocation or release in measured processing or reset. A frame conversion sufficed without scratch or a new standalone API. This is not native f32 detector arithmetic, a throughput comparison or a deployment check.

### Planar compressor blocks

At `976a0ac` on macOS arm64 with Rust 1.98.0, [planar tests](../../crates/chassis-dsp/tests/dynamics.rs) compared 37 asymmetric frames with packed and per-frame delivery. Sample and reduction bits matched through irregular and empty blocks, silence, 1:1 release and threshold and ratio edits. Length pairs (3, 2), (2, 3), (0, 3) and (3, 0) returned both counts without changing sample or reduction bits. Corrected retries matched uninterrupted frame processing. Thread-local probes saw no heap activity in the measured paths.

Release checks passed: 18 dynamics tests, five dynamics doctests, 15 aligned-input tests and the compressor and stereo layout correctness preflights. The [offline application](../../crates/chassis-runtime/examples/aligned_inputs.rs) and its isolated consumer exported 13 stereo frames (208 bytes) and reproduced frames 11..13 with six input and six drain frames. All three isolated core consumers passed. Workspace totals were 582 default and 622 all features. Warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-feature all-target Clippy on 1.98.0 and 1.101.0. The [earlier layout timings](#planar-stereo-chain) do not measure this revision.

### Compressor ratio edits

At `baeb25f` on macOS arm64 with Rust 1.98.0, the [dynamics tests](../../crates/chassis-dsp/tests/dynamics.rs) held the key at 0 dBFS and stepped through 2:1, 1:1, 4:1 and 2:1. Thresholds of −20, −16, −16 and −8 dBFS gave targets of 10, 0, 12 and 4 dB. Each interval lasted one time constant (four attack or eight release frames at 1 kHz). Reduction followed the independent exponential reference within 1e−11 dB, reaching 6.321206, 2.325442, 8.440929 and 5.633726 dB respectively. Stereo output matched externally keyed gain bit for bit with chunk sizes 1, 3 and 8.

Mono checks covered immediate and complete release, re-entry from unity, clone isolation and reset. Rejected edits left readings and subsequent gains unchanged. Thread-local probes saw no heap activity in the measured edit and processing paths. All 16 release dynamics tests, four dynamics doctests, the linked compressor example and compressor and stereo layout correctness preflights passed. Workspace totals were 579 default and 619 all features. Three isolated core consumer regressions, warning-denied DSP rustdoc, cargo-deny and cargo-machete passed. Formatting and warning-denied all-feature all-target Clippy passed on 1.98.0 and 1.101.0. No timing or callback deadline claim.

### Compressor threshold edits

At `4122fc3`, macOS arm64, Rust 1.98.0:

```sh
cargo +1.98.0 test --release --locked -p chassis-dsp --test dynamics
cargo +1.98.0 test --release --locked -p chassis-runtime --example embedded_compressor
cargo +1.98.0 test --release --locked -p chassis-dsp -p chassis-runtime --all-features
cargo +1.98.0 bench --locked -p chassis-dsp --bench compressor --bench stereo_layout -- --verify-only
cargo +1.98.0 test --workspace --locked --all-features
```

All 10 dynamics and 11 insert tests passed, along with 359 release DSP/runtime tests, 24 compressor and 12 layout preflights, and 544 all-feature workspace tests. The [linked edit test](../../crates/chassis-dsp/tests/dynamics.rs) starts with 10 dB reduction from a right-channel peak. After 240 quiet frames at 48 kHz and 10 ms release, the remaining reduction is 10 × exp(−0.5) dB. Lowering the threshold from −20 to −46 dBFS makes the new target 3 dB. Both channels followed the analytical release toward that target within 1e−11 dB for the fixture. A fresh detector reached 3 dB immediately instead.

The [setter](dynamics.md#threshold-changes) is additive. No constructor, fixed-setting arithmetic, component parameter, serialized state or deployment identity changed. Heap probes covered valid and rejected edits with processing. The preflights check correctness, not timing.

### Compressor timing edits

At `b0b279d` on macOS arm64 with Rust 1.98.0, [dynamics tests](../../crates/chassis-dsp/tests/dynamics.rs) changed attack during attack and release during release at 1,000, 1,234.5678, 48,000 and 768,000 Hz. Reduction matched independent exponential steps within 1e-11 dB, including 0 and 60,000 ms edits. Static targets and reduction at the edit were unchanged. Failed edits preserved both time constants and subsequent gain bits against an uninterrupted clone. Reset retained successful edits. Stereo blocks split into 2, 0 and 5 frames matched per-frame output bitwise. Thread-local probes saw no heap activity in measured paths.

Default and all-feature release builds each passed 24 dynamics tests and seven dynamics doctests. Workspace totals were 649 default and 689 all features. The linked compressor example and three isolated core consumers passed. Compressor and stereo layout benchmark correctness preflights passed; they do not measure edit cost or qualify deadlines. Warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Compressor static curve

At `7925b04` on macOS arm64 with Rust 1.98.0, [dynamics tests](../../crates/chassis-dsp/tests/dynamics.rs) compared 30 static points against independent output levels and instantaneous processing within 1e-11 dB. Checks covered silence, both finite f64 extremes, invalid levels and reset. At 1 kHz with 4 ms attack and 8 ms release, edits changed the target to 10, 4, 0 and 6 dB without changing the current reduction. Observed reduction matched the analytical time-constant response and every gain step matched an uninterrupted clone bitwise. Thread-local probes saw no heap activity during the measured paths.

The [isolated linked compressor](../../crates/chassis-dsp/examples/linked_compressor.rs) reported a 3 dB target at −40 dBFS after the threshold edit. Smoothed reduction was 4.127663 dB after 721 frames and 2.503554 dB after a further 5 ms of silence. All three isolated core consumers passed.

Default and all-feature release builds each passed 21 dynamics tests and six dynamics doctests. Workspace totals were 645 default and 685 all features. Compressor and stereo layout benchmark correctness preflights passed, without new timing measurements. Warning-denied DSP rustdoc, cargo-deny and cargo-machete passed, along with formatting and warning-denied all-target all-feature Clippy on Rust 1.98.0 and 1.101.0.

### Compressor gain reduction

At `a5a64aa` on macOS arm64, all 11 [release dynamics tests](../../crates/chassis-dsp/tests/dynamics.rs) passed on Rust 1.98.0. A right-only unit peak at −20 dBFS threshold, 2:1 ratio and zero attack produced 10 dB reduction. After 240 silent frames at 48 kHz with 10 ms release, the reading matched `10 × exp(−0.5)` within 10⁻¹¹ dB. Repeated reads between 17-frame chunks preserved sample bits and final reduction against an uninterrupted clone. The thread-local heap probe recorded no allocations or frees during the measured reads, processing and reset.

All three [isolated consumers](#isolated-core-consumers) passed. The DSP-only example matched 721 stereo frames bitwise against frame processing. Its 4.127663 dB reading agreed with the nonzero output/input ratio and the analytical release curve. Another 5 ms of silence reduced it to 2.503554 dB.

Workspace tests passed (552 default, 576 all features), as did formatting and warning-denied all-target, all-feature Clippy on Rust 1.98.0 and 1.101.0, cargo-deny and cargo-machete. The accessor reads the existing scalar; no processing arithmetic or storage changed. No timing or host qualification was run.

### External compressor detection

At `2bd4c89` on macOS arm64, all 13 [release dynamics tests](../../crates/chassis-dsp/tests/dynamics.rs) passed on Rust 1.98.0. Over 257 frames, the signed mono key selected by magnitude and the linked stereo key produced identical gain bits. Applying the gain reproduced mono self-detection and both stereo channels bitwise. Stereo block sizes 1, 17, 64 and 257 preserved final reduction. A separate analytical check switched keys, edited threshold, followed release into self-detection and checked reset and unity ratio. The thread-local heap probe observed no allocations or frees in that sequence.

All three [isolated consumers](#isolated-core-consumers) passed. The DSP-only caller used a right-only unit peak to duck a separate stereo signal. After 240 silent key frames at 48 kHz, reduction fell from 10 to 6.065307 dB despite the continuing program. Both output channels matched the analytical gain.

The compressor benchmark passed 24 partition preflights with `--verify-only`; no timing run was made. Workspace tests passed (555 default, 582 all features), as did warning-denied DSP rustdoc, cargo-deny and cargo-machete. Formatting and warning-denied all-target all-feature Clippy passed on Rust 1.98.0 and 1.101.0.

### Mixed stereo path

At `ab2001b`, macOS arm64, Rust 1.98.0:

```sh
cargo +1.98.0 run --release --locked -p chassis-runtime --example mixed_path
cargo +1.98.0 test --release --locked -p chassis-runtime --example mixed_path
cargo +1.98.0 test --release --locked -p chassis-runtime --test serial_chain --test routing --test parallel_merge --test realtime_alloc --test render
```

All three [example tests](../../crates/chassis-runtime/examples/mixed_path.rs) and 77 composition, allocation and render regressions passed. The 117-frame fixture matched direct f64 processing bit for bit on both lanes with offline blocks up to 64 frames and realtime-mode blocks up to 1, 12, 17 or 31. A right peak precedes the threshold edit at frame 41; gain halves at frame 53 before a left peak at 89. Reset cleared reduction while retaining both settings. The gain reported zero latency and tail with no restart request.

Shape and threshold errors allowed retry. Invalid gain automation after a committed peak and a test processor returning an error after overwriting scratch both left caller samples intact despite detector advancement. The [path](composition.md#caller-owned-mixed-path) refused reset and retry. Fresh processing replayed the source from frame zero. Heap probes found no allocation or deallocation in the exercised processing, rejection, reset and failure calls. These are headless checks, not deadline measurements.

All-feature release DSP/runtime tests (362) and all-feature workspace tests (547) passed. Formatting and warning-denied all-target runtime Clippy passed on Rust 1.98.0 and stable.

### Metered stereo export

At `3774b1d` on macOS arm64, Rust 1.98.0:

```sh
cargo +1.98.0 run --release --locked -p chassis-runtime --example aligned_inputs
cargo +1.98.0 test --release --locked -p chassis-runtime --example aligned_inputs
cargo +1.98.0 test --release --locked -p chassis-runtime --all-features --example aligned_inputs
```

The [offline example](../../crates/chassis-runtime/examples/support/source_tails.rs) consumed ten frames, drained six and trimmed three. Four schedules (including single-frame, uneven and explicit zero-frame calls) each exported the full 13 frames, overlap [3,9), tail [10,13) and empty [13,13). All 16 byte streams matched separately rendered, placed and summed inserts checked against hand-placed samples. Channel readings matched whole-slice sample peak, RMS and completed true peak on each crop. The full right channel peaked at 0.5 before finalization and an estimated 0.645384 afterward.

A five-frame drain limit left 12 frames. Cancelling after two drain frames left nine presentation frames, six in the requested [3,13) crop. A 200-byte destination accepted 12 stereo frames and half of the last one before `WriteZero`. A second writer accepted all 208 bytes but failed on flush. Each prefix matched the reference and no failure returned measurements. Fresh attempts used new activations, meters and storage.

The [export loop](composition.md#metered-stereo-export) uses two eight-frame stereo f64 buffers, 128 bytes of PCM staging and fixed meter state. The thread-local probe observed no allocation or release inside `RenderPlan::run` with the bounded writers. Setup, teardown, flush, meter finalization and the whole-buffer reference are outside this probe. Input clips are resident. No codec, filesystem, durability or callback deadline was tested.

At `97af2a3` the default and all-feature workspace suites passed (533/557), as did 65 release render, compensation and realtime allocation tests and 16 release meter tests. After refining the cancellation check, the release example passed with default and all features; formatting and warning-denied workspace Clippy passed on 1.98.0 and stable.

### Streamed placed sources

At `8c46aab` on macOS arm64, Rust 1.98.0, reran the [metered export commands](#metered-stereo-export). The [two readers](../../crates/chassis-runtime/examples/support/pcm_inputs.rs) delivered at most three and eleven bytes per read, splitting both samples and frames. All 16 schedule/selection pairs still matched the separately rendered resident reference in bytes, counts and channel readings. Cutoff, drain cancellation, short writes and failed flushes retained their previous behavior.

- Cancellation at input frame three consumed two frames from A and none from B. In separate runs B ended three bytes short or returned `InvalidData` there. Both readers had advanced into the second block. The export propagated `UnexpectedEof` or `InvalidData`, left exactly the first two presentation frames in the sink and returned no summary. Fresh attempts passed.
- A generated run repeated each pattern 4,096 times at 16-frame intervals, with read caps of 17 and 29 bytes. It consumed 65,530 timeline frames, drained six and trimmed three. A checking writer matched all 1,048,528 bytes (65,533 stereo frames) to the repeated short reference with silence between periods. Sample peaks matched one period, RMS matched summed period energy divided by the actual frame count then square-rooted within 1e−12, and completed inter-sample peaks matched a 93-frame reference covering both edges and all interior 64-tap windows.
- Each generated reader retained one 256-byte period. The [export](composition.md#metered-stereo-export) uses an eight-frame input staging buffer per read alongside fixed planar scratch, output staging and meter state. The heap probe saw no allocation or release during the render loop with these fixtures. This is a storage check, not a filesystem, decoder, throughput or realtime I/O qualification.

On 1.98.0, focused release example, render, compensation and realtime allocation checks passed (60 default, 66 all features), as did workspace tests (533/557). Formatting and warning-denied workspace Clippy passed on 1.98.0 and stable.

### Bounded presentation selections

At `35b3b45` on macOS arm64 with Rust 1.98.0, reran the [metered export commands](#metered-stereo-export). The [aligned example](../../crates/chassis-runtime/examples/support/source_tails.rs) checked all 105 valid half-open ranges of the 13-frame presentation, including 14 empty ranges, under four schedules. All 420 selections matched the reference bytes and per-channel sample peak, RMS and completed inter-sample peak. Reader positions matched each clip's overlap with the consumed input. Valid empty selections consumed nothing; reversed and out-of-bounds ranges failed before processing.

The [reader fault check](../../crates/chassis-runtime/examples/support/pcm_inputs.rs) requested eight-frame blocks and failed B immediately after its second stereo frame. Selecting [1,2) consumed five timeline frames (four A, two B) with no drain and succeeded. Extending to [1,3) or making a full-project pass with crop [1,2) reached the error. Selecting [0,12) succeeded after five drain steps, whereas limiting the project drain to five returned an incomplete result. Drain cancellation, partial-frame writes and failed flushes withheld measurements in both modes.

The bounded-writer heap probe saw no allocation or release in the render loop. The existing 16 project crops and generated 65,533-frame export still passed. Focused release example, render, compensation and realtime allocation tests passed (60 default, 66 all features), as did workspace tests (533/557). Formatting and warning-denied workspace Clippy passed on Rust 1.98.0 and stable. This checks [early stopping](composition.md#bounded-presentation-selections), not seek performance or random access.

### Finite echo preroll

At `0e5eafa` on macOS arm64, Rust 1.98.0, reran the [aligned example commands](#metered-stereo-export). The [seekable reader checks](../../crates/chassis-runtime/examples/support/pcm_inputs.rs) compared all 105 valid ranges under four schedules against sequential replay. Output bytes, channel readings, frame counts and drain lengths matched. Reader byte counts matched clip overlap with the shortened pass. Starting at frame 2 instead of 1 for [8,9) lost the first A echo: the left sample was 16 instead of 17.

For the last two frames of the 65,533-frame presentation, replay from zero consumed 65,530 input frames and drained six. Repositioning the same exhausted readers for [65,531,65,533) started at 65,524. The pass consumed six timeline frames and drained six, reading two A frames and six B frames (128 bytes total). Output bytes and both channels' readings matched. This compares work counts, not elapsed seek time.

An invalid range left both cursors unchanged. A rejected second seek and a premature EOF after seeking failed before any selected bytes were written. The bounded render loop still passed its heap probe; seeking and activation occur outside that loop. Focused release tests passed (60 default, 66 all features), as did the workspace suites (533/557), formatting and warning-denied workspace Clippy (1.98.0 and stable). These [finite-history results](composition.md#finite-echo-preroll) cover generated seekable PCM and fixed settings, not arbitrary processors, files or codecs.

### Held gain on seek

At `a0de0d6` on macOS arm64, Rust 1.98.0, the [aligned example](../../crates/chassis-runtime/examples/support/pcm_inputs.rs) compared two automated selections with sequential replay and independently placed samples. In the final period beginning at frame 65,520, A’s simultaneous sets at relative frame 1 ended at 0.5. A changed to 0.25 at frame 5. B supplied a step at every frame from 1 through 9 and a pending step at the input end.

| Absolute selection | Replay origin | Input + drain | PCM frames read A / B |
| --- | ---: | ---: | ---: |
| [65,528,65,533) | 65,521 | 9 + 6 | 5 / 9 |
| [65,531,65,533) | 65,524 | 6 + 6 | 2 / 6 |

Both sequential passes consumed 65,530 input frames and drained six. For each selection, three seek schedules matched both channels’ readings and output bytes, including a full eight-event block. Removing only A’s pre-origin edits doubled the first right echo of the tail-only selection from 0.25 to 0.5 despite unchanged audio preroll. A separate cursor check distinguished offset-zero delivery from restoration and verified no consumption on empty calls or drain. Invalid order, NaN and out-of-range edits failed preparation, even when a later set would mask the bad value.

The [held-gain example](composition.md#held-gain-on-seek) retained the render-loop heap probe and the 420 fixed-gain comparisons. The [focused release checks](#metered-stereo-export) passed in both feature configurations (128 tests combined), as did workspace tests (534 default, 558 all features). Formatting and warning-denied workspace Clippy passed on 1.98.0 and stable. This covers plain gain steps, not ramps, modulation or arbitrary processor history.

### Compressor before automated echoes

At `d9d31c1` on macOS arm64 with Rust 1.98.0, the [compressor seek check](../../crates/chassis-runtime/examples/support/compressor_seek.rs) compared [65,531,65,533) with a cropped full export. A left peak of 10 at 65,510 caused 10 dB reduction (0 dBFS threshold, 2:1, instant attack). At 48 kHz with 10 ms release, the right sample at 65,524 saw 10 × exp(−14/480) dB of reduction. After half gain and a half-level echo the selected right sample was 0.081717, agreeing with the analytical value within 1e−14. A fresh detector at 65,524 gave 0.25.

| Checkpoint | Replay origin | Timeline input + drain | PCM frames read A / B |
| --- | ---: | ---: | ---: |
| 65,525 (too late) | 0 | 65,530 + 6 | 16 / 65,527 |
| 65,524 | 65,524 | 6 + 6 | 2 / 6 |
| 65,517 | 65,517 | 13 + 6 | 9 / 13 |

All three schedules matched the reference bytes and both channels’ readings for each row. Changing input at 65,517 changed the result without invalidating that checkpoint. Changing the earlier transient invalidated it; an intentionally stale clone differed, while fallback replay matched the edited reference. Both edits were checked under the same three schedules.

One checkpoint including its frame number occupied 48 bytes on this target. Its separate cold pass processed every timeline frame before the boundary, including leading silence. For 65,517 that meant 65,517 detector steps, seven A frames read and no B reads. Truncating that prefix by one byte prevented capture. The table excludes construction; these are work counts, not timing results.

The [shared render loop](composition.md#compressor-before-automated-echoes) passed its heap probe. The [focused release checks](#metered-stereo-export) passed (61 default, 67 all features), as did workspace tests (534/558), formatting and warning-denied workspace Clippy (1.98.0 and stable).

### Checkpoint capture during export

At `b8380f3` on macOS arm64, Rust 1.98.0, the [aligned example](../../crates/chassis-runtime/examples/support/compressor_seek.rs) captured at input boundaries 0, 65,517, 65,520, 65,524, 65,525 and 65,530. Frame 65,517 was tested inside an eight-frame block and exactly at a block end. The schedules included zero calls. Each captured state matched a release probe on a separately processed prefix. Subsequent selections matched the sequential reference bytes and channel measurements under three schedules, including fallback from checkpoints later than the required audio.

With and without capture at 65,517, the full project produced identical reports, both channels’ readings and all 1,048,528 bytes. Each pass read 16 A frames and 65,527 B frames. The detector cursor advanced once per input frame (65,530 steps) and never during the six drain frames. The [prior separate pass](#compressor-before-automated-echoes) added 65,517 detector steps and read seven additional A frames for that checkpoint. Inline capture kept one 48-byte candidate in addition to live state on this target. The full-output test preallocated its comparison destinations outside the heap probe. These are work and storage counts, not a wall-clock speedup.

Requesting 65,531 failed before either read. With a candidate requested at 65,516, cancellation after 65,520 input frames, premature EOF, a short write and a failed flush all withheld the new result. The previously saved 65,517 state still reproduced the selection. The [capture path](composition.md#checkpoint-capture-during-export) passed the render-loop heap probe, [focused release checks](#metered-stereo-export) (61 default, 67 all features), workspace tests (534/558), formatting and warning-denied workspace Clippy (1.98.0 and stable).

### Staged file export

At `e3fe87d` on macOS arm64, Rust 1.98.0, ran the [staged export test](../../crates/chassis-runtime/examples/support/staged_export.rs) in a disposable directory:

```sh
cargo test --release --locked -p chassis-runtime --example aligned_inputs staged_export
```

The previous and proposed renders differed in PCM, channel readings and linked detector response at checkpoint 4. Exclusive creation preserved a pre-existing sibling. Cancellation left 80 bytes (five presentation frames) in staging. An injected flush failure followed all 208 bytes. An injected denial at the rename boundary checked the complete candidate and unchanged destination together. A separate native rename of a file onto a directory failed. Each failure preserved the original regular file, readings and checkpoint response, with no owned staging file left behind. A fresh retry replaced the regular file via `std::fs::rename`; all 208 bytes, both channels’ readings and the saved detector probe matched an independent in-memory render.

The [publication policy](composition.md#staged-file-export) was tested with generated input and real local output files. No other platform, storage durability or callback deadline is qualified. Focused release tests passed (62 default, 68 all features), as did workspace tests (535/559), formatting and warning-denied workspace Clippy (1.98.0 and stable).

### Offline export walkthrough

At `ef36980` on macOS arm64, Rust 1.98.0, the [metered export commands](#metered-stereo-export) exercise two paths. Running the [example](../../crates/chassis-runtime/examples/aligned_inputs.rs) printed measurements for 13 stereo frames (208 bytes). With compression and gain steps on A, left and right sample peaks were 32 and 0.875. The checkpoint at input 4 reproduced [11,13) byte for byte with six input and six drain frames. The normal run does not execute the long fixture or touch the filesystem for audio.

Testing the same example ran 15 named cases. The [reference checks](../../crates/chassis-runtime/examples/support/export_checks.rs) still compare the uncompressed mix with hand-placed samples and separately rendered inserts. All 420 selection comparisons retained byte, reading and work-count checks. Other cases cover [heap-free streaming](../../crates/chassis-runtime/examples/support/aligned_stream.rs), [fragmented input and gain history](../../crates/chassis-runtime/examples/support/pcm_inputs.rs), [stateful replay and invalidation](../../crates/chassis-runtime/examples/support/compressor_seek.rs), cancellation and [staged file replacement](#staged-file-export).

The same 15 test names ran in default and all-feature workspace tests (547/571 passed) and focused release runs with compensation, render and realtime allocation tests (74/80 passed). The higher counts reflect separately discovered checks, not additional platform coverage. Formatting and warning-denied workspace Clippy passed on 1.98.0 and stable.

### Independent offline application

At `1b89acc` on macOS arm64 with Rust 1.98.0, ran the [isolated core consumer command](#isolated-core-consumers) from a clean depth-one local checkout with an empty Cargo home. The DSP-only and runtime-only runs still passed. The third Cargo project used the [three walkthrough sources](../../README.md#use-chassis-from-another-cargo-project) without any test modules. Metadata contained the application and only `chassis-runtime` and `chassis-dsp`, both pinned to the same local Git commit. The check compares package names, sources and multiplicities regardless of metadata order.

The locked release run exported 13 stereo frames (208 bytes). The last two frames matched a checkpoint-backed replay byte for byte with six input and six drain frames. In a disposable commit, ignoring the checkpoint reproduced the audio but consumed ten input frames, failing the release assertion. Adding `chassis-time` to the generated application separately failed metadata validation. All temporary consumers were removed on success and both failures.

Ruff lint and formatting and Arbitre without ShellCheck passed. This checks the standalone application build and execution, not the [workspace-only regressions](#offline-export-walkthrough), hosted CI results, adapter behavior or host support.

### Delayed mixed path

At `3cd59eb`, macOS arm64, Rust 1.98.0, reran the [mixed example commands](#mixed-stereo-path) with `--test compensation` added to the regression command. Six example tests and 81 focused regressions passed. All-feature release DSP/runtime tests (365), all-feature workspace tests (550), formatting and warning-denied runtime Clippy passed; formatting and Clippy also passed on stable.

The [delayed reference](../../crates/chassis-runtime/examples/support/delayed_mix.rs) places direct samples and echoes by absolute frame index. Both lanes matched bit for bit in offline and realtime modes for block limits 1, 5, 12, 17 and 64, with a three-frame pure delay and a five-frame delay plus a three-frame echo. The final source impulse at frame 116 drained through frame 119 or 124 respectively, followed by one silent guard frame. Threshold and gain edits remained at source frames 41 and 53.

Reset discarded both pending branches. After retrying a shape error, an invalid wet gain event left caller audio and all five queued dry frames intact. The path refused reset and retry. Heap probes observed no allocation or deallocation in the exercised calls, including reset, tail queries and rejection. No live deadline or general routing claim follows.

### Ordered mixed steps

At `c719031`, macOS arm64, Rust 1.98.0, repeated the [delayed path checks](#delayed-mixed-path). All eight example tests, 81 focused regressions, 367 release all-feature DSP/runtime tests and 552 all-feature workspace tests passed. Formatting and warning-denied all-target runtime Clippy passed on Rust 1.98.0 and stable.

The [ordered fixture](../../crates/chassis-runtime/examples/support/mixed_steps.rs) used 16 source points, including a full 12-point first block at capacity 64. Repeated edits at frames 16 and 63 exercised last-value ordering at both boundaries under different partitions. Both lanes matched independently specified effective settings bit for bit in offline and realtime modes at block limits 1, 16, 17, 31 and 64. The completed gain matched after each block. A quiet probe after reset checked both final settings. The delayed mix also passed without splitting at the threshold edit.

Overflow, decreasing source frames across destinations, points outside the block, invalid gain and a late invalid threshold followed by a valid replacement all rejected before live advancement. Caller samples were unchanged and a quiet retry matched continued release. Heap probes observed no allocation or deallocation in the exercised routing calls. These checks do not measure runtime overhead.

### Mixed execution baseline

At `ea5d707`, Apple M3 Max, macOS 26.7.5 arm64, AC power, Rust 1.98.0, release profile and default features:

```sh
cargo +1.98.0 test --release --locked -p chassis-runtime --example mixed_path
cargo +1.98.0 build --release --locked -p chassis-runtime --example mixed_path
for i in 1 2 3 4 5 6; do target/release/examples/mixed_path --measure; done
```

The [comparison](../../crates/chassis-runtime/examples/support/mixed_measure.rs) runs the example's actual `Path::routed` in realtime mode against direct linked compression and multiplication in one loop. Both stage the scalar detector, use 1,024 bytes of planar f64 audio scratch and copy out completed blocks. Direct code asserts valid inputs and holds gain in one scalar. It does not provide a schema, durable parameter store, activation or recoverable errors. The routed path uses two fixed 12-entry edit arrays, runtime storage and a separate in-place gain pass. This comparison cannot attribute the difference to routing alone.

Each pass processes 65,536 deterministic stereo noise frames, with the last 128 of every 512 at 1% amplitude. Sparse means one step every 256 frames; full means six threshold and six gain steps **per block**, so full event density changes with block size. Preflight compares both lanes bitwise, completed gain, quiet continuation and a reset peak probing the held threshold after every block. Timed passes check all output bits after timing. Setup, input copies and retirement are excluded. Batch timing includes slicing the ordered stream and processing. Separate instrumented passes time individual calls after slicing.

Each run alternated path order over 12 rounds per case. Values below are **ns per stereo block**, derived from batch durations, not individual call percentiles. Direct and routed columns are medians of six run medians. The last column summarizes the six within-run differences, so it need not equal the difference of the columns.

| Frames | Steps | Direct | Routed | Added median [min, max] |
| ---: | --- | ---: | ---: | ---: |
| 8 | none | 90.7 | 223.7 | 132.0 [125.9, 136.8] |
| 8 | sparse | 95.2 | 237.1 | 141.8 [137.4, 145.0] |
| 8 | full | 155.1 | 374.1 | 218.3 [212.2, 223.2] |
| 32 | none | 342.8 | 537.9 | 194.7 [191.5, 221.5] |
| 32 | sparse | 339.7 | 545.6 | 206.8 [205.0, 214.0] |
| 32 | full | 412.1 | 662.2 | 249.6 [242.0, 262.2] |
| 64 | none | 692.8 | 941.6 | 248.7 [246.2, 251.8] |
| 64 | sparse | 691.5 | 966.9 | 275.1 [268.8, 279.4] |
| 64 | full | 760.8 | 1082.7 | 327.0 [305.8, 363.0] |

Empty clock reads had median 0 ns, p99 42 ns and maximum 83 ns across the runs. Individual routed call p99s ranged from 292 to 1,375 ns; the largest observation was 65,458 ns. Clock granularity matters for small calls. These are neither callback guarantees nor evidence of a processor-caused stall.

All nine partition/workload preflights passed. Nine release example tests, 81 focused regressions, 368 release all-feature DSP/runtime tests and 553 all-feature workspace tests passed. Formatting and warning-denied all-target runtime Clippy passed on Rust 1.98.0 and stable. Keep the direct option for callers needing only arithmetic. Isolate the small-block difference before extracting shared execution code.

### Mixed execution cost isolation

At `38265ac`, repeated the [baseline commands](#mixed-execution-baseline) on the same M3 Max, AC power, macOS 26.7.5 arm64, Rust 1.98.0, default features and release profile. Use that section's original revision for the earlier unity-gain comparison. Here every path starts at gain 0.625 set before timing. The [harness](../../crates/chassis-runtime/examples/support/mixed_measure.rs) now emits each round's batch duration as well as summaries.

- **Fused** multiplies both lanes in the direct compressor loop. **Split** applies gain in separate planar passes on the same scratch, specializing for at most one step in a block.
- **Manual** uses the same one-point limit to build a context and call the managed stage through `Path::process`. **Routed** accepts the full 12-point budget through `Path::routed` with source checks, destination arrays and gain prevalidation. Both run the same gain processor and runtime admission. All four include source slicing, stage the detector and publish completed audio. Preparation, teardown and output checks are outside timing.
- Sparse has one step per 256 frames at offset four in the affected block. Only fused and routed take the full-budget workload; do not use that pair to apportion costs. Before measurement each variant matched fused output, held gain, quiet continuation and the post-reset threshold probe after every block.

Six runs, 12 rounds each, 65,536 frames per batch. Four balanced orders rotate each variant through every position and every preceding variant. For each adjacent column comparison below, subtract batch durations **within each round**, divide by blocks per batch, then take the median within each run. Values are medians [min, max] of those six estimates, in ns per stereo block.

| Frames | Steps | Split − fused | Manual − split | Routed − manual |
| ---: | --- | ---: | ---: | ---: |
| 8 | none | 4.2 [3.8, 4.4] | 123.4 [119.2, 124.4] | 7.4 [7.0, 8.4] |
| 8 | sparse | 2.4 [2.0, 3.3] | 126.0 [123.5, 126.9] | 14.9 [12.4, 17.0] |
| 32 | none | 30.2 [25.8, 31.3] | 161.7 [154.6, 179.3] | 7.8 [7.6, 9.0] |
| 32 | sparse | 32.5 [0.6, 38.7] | 160.0 [157.8, 194.0] | 22.9 [17.9, 28.0] |
| 64 | none | 9.1 [−0.1, 40.4] | 241.4 [208.7, 331.6] | 9.9 [7.6, 13.5] |
| 64 | sparse | 15.4 [−55.8, 46.1] | 221.0 [213.5, 246.4] | 33.5 [19.2, 46.1] |

The largest difference in every case was manual versus split. That changes context construction, buffer access, validation, gain traversal, cursor evaluation and completion together. It does not identify an individual hot function. The 64-frame loop-only difference even changed sign between runs. Keep the existing routing and public interfaces. Test held-gain evaluation separately before changing the managed path.

Empty clock p99 was 42 ns, with a 16,917 ns maximum. One separately timed fused call reached 43.5 ms. Retain these observations without assigning them to DSP or treating batch estimates as deadline bounds. Nine example tests, 81 focused regressions, 368 release all-feature DSP/runtime tests and 553 all-feature workspace tests passed. Formatting and warning-denied runtime Clippy passed on Rust 1.98.0 and stable.

### Held gain trial

At `8cca470`, Apple M3 Max, AC power, macOS 26.7.5 arm64, Rust 1.98.0 release, default features:

```sh
cargo +1.98.0 test --release --locked -p chassis-runtime --example mixed_path
cargo +1.98.0 build --release --locked -p chassis-runtime --example mixed_path
for i in 1 2 3 4 5 6; do target/release/examples/mixed_path --measure-held; done
```

Both variants used the [same routed path](../../crates/chassis-runtime/examples/support/mixed_measure.rs), gain schema, initial gain 0.625, activation settings, f64 stereo mapping and output commit. At that revision the walkthrough queried its cursor every frame. The benchmark-only candidate queried it once at offset zero only for positive frame counts with no parameter events. A threshold-only edit still allows that shortcut because the compressor consumes it upstream. All gain edits use ordinary cursor traversal. Full blocks always carry gain edits and serve as a fallback control.

Each run alternated order over 12 rounds of 65,536 frames using the [same workloads and timing boundaries](#mixed-execution-baseline). Columns show median batch-derived ns per stereo block across six run medians. Savings subtract candidate from walkthrough within each round, then summarize the six run medians. Percentages use the paired walkthrough time as denominator before taking medians. Negative savings mean a slowdown.

| Frames | Steps | Walkthrough | Candidate | Saved ns [min, max] | Saved |
| ---: | --- | ---: | ---: | ---: | ---: |
| 8 | none | 218.5 | 212.1 | 7.4 [6.4, 8.3] | 3.4% |
| 8 | sparse | 231.8 | 223.9 | 7.2 [5.3, 17.8] | 3.1% |
| 8 | full | 372.7 | 378.1 | −6.0 [−10.0, −4.0] | −1.6% |
| 32 | none | 534.0 | 472.9 | 61.4 [58.3, 92.1] | 11.5% |
| 32 | sparse | 549.6 | 492.9 | 55.8 [54.1, 57.5] | 10.3% |
| 32 | full | 670.2 | 680.9 | −10.2 [−13.0, −5.6] | −1.5% |
| 64 | none | 953.9 | 829.7 | 123.8 [115.1, 141.2] | 12.9% |
| 64 | sparse | 969.1 | 862.0 | 108.3 [96.1, 115.2] | 11.2% |
| 64 | full | 1103.2 | 1110.0 | −7.2 [−13.8, −4.5] | −0.7% |

All nine cases passed the output, completed gain and detector preflights. Direct stage checks covered zero, one and 64 frames, a ramp returning to its starting value, a last-frame step followed by an empty event stream, invalid gain and 65-frame rejection. The heap probe saw no traffic during those calls. Empty clock p99 was 42 ns, maximum 13,375 ns; the largest separately timed call was 85,042 ns. The paired batch differences are not individual call latencies.

The 32- and 64-frame results justify trying a processor-local change for mostly held controls, not a runtime-wide shortcut. The full-budget loss was consistent; the test does not isolate branch cost from compiler effects. Neither the walkthrough nor its deployment consumers changed. Ten example tests, 93 focused parameter and composition regressions, 369 release all-feature DSP/runtime tests and 554 all-feature workspace tests passed. Formatting and warning-denied runtime Clippy passed on Rust 1.98.0 and stable.

### Shared held gain

At `117f25c`, the [shared walkthrough](../../examples/stereo-gain/gain.rs) resolves the effective gain once on nonempty event-free blocks. The [per-frame reference](../../crates/chassis-runtime/examples/support/per_frame.rs) remains separate. Both precisions matched bit for bit on held values, a ramp returning to its initial value, a final step and subsequent blocks without edits. At input 0.3 and gain 0.33333333 the f32 check distinguishes coefficient rounding before multiplication from late narrowing. Zero frames, invalid gain, excessive length, completed controls and heap probes passed.

Repeated the [held-gain commands and paired analysis](#held-gain-trial) on the same M3 Max, AC power, macOS 26.7.5 arm64, Rust 1.98.0, release defaults. The benchmark now compares `PerFrame` with `Routed` (the walkthrough). Positive savings mean faster processing. These are **f64** mixed-path results, not f32 or plug-in timings.

| Frames | No edits | Sparse | Full | No-edit savings, ns/block [min, max] |
| ---: | ---: | ---: | ---: | ---: |
| 8 | 4.2% | 3.4% | −2.4% | 9.3 [8.0, 9.6] |
| 32 | 11.5% | 9.8% | −2.1% | 62.1 [60.0, 65.5] |
| 64 | 12.8% | 10.9% | −0.8% | 122.6 [120.1, 145.0] |

All six run medians favored the change on empty and sparse workloads. Full-budget results favored the reference except in one 64-frame run. Empty clock p99 was 42 ns and maximum 10,292 ns; the largest separately timed call was 45,166 ns. Keep the processor-local branch for the walkthrough's mostly held control. Do not apply it globally.

- **Rust:** 530 default and 554 all-feature workspace tests passed, as did 369 all-feature release DSP/runtime tests, 10 mixed example tests, 93 focused regressions, three main-only CLAP tests and 20 isolated VST3 tests. Formatting and warning-denied workspace Clippy passed on Rust 1.98.0 and stable.
- **Direct and CLAP:** copied the [walkthrough](../../examples/stereo-gain/README.md) outside the workspace with local Git dependencies pinned to this revision. Direct render and state recall passed. The packaged macOS bundle passed 35 checks with nine skipped, no failures or warnings under the rebuilt patched validator at `b2f1d9b79b1d264a5747f46707d72b1aa40a02ef`. The separate fuzz check below failed.
- **Isolated VST3:** the [validator script](../../.github/scripts/check-vst3-validator.sh) passed the independent C++ host checks, 51 validator self-tests and 47 tests on each bundle. Gain still intentionally omits bypass. No DAW or live deadline qualification.

#### Walkthrough CLAP fuzz failure

`clap-validator fuzz -j2 -d5s` reported subnormal output for the standalone walkthrough package. With the SDK fixed at `117f25c`, rebuilt the plug-in separately with `gain.rs` from `0a6a61b` and `117f25c`. Running `clap-validator fuzz --reproduce SEED PATH` produced byte-identical failure reports between versions for each seed: `3605058162657264529`, `11855058083889491094`, `14778363609108883645`, `9990369913521807750`. The walkthrough multiplies without subnormal cleanup. These failures predate the held-value change. They concern this package, not the distinct workspace gain or conformance fixture.

### Walkthrough output boundary

At `fcdcdf3`, the [shared gain](../../examples/stereo-gain/gain.rs) replaces subnormal products with signed zero in the destination precision. It does not pre-flush operands, change the host floating-point mode or alter the standalone numerical library. The [boundary tests](../../crates/chassis-runtime/examples/support/per_frame.rs) reproduced the failure before the fix in both precisions using normal operands. At gain 0.5, checked both signs of zero, half the smallest normal, the largest subnormal, the smallest normal and ordinary output against independent expected bits. Timed steps and subsequent held blocks passed without observed heap operations. A subnormal coefficient multiplied by two still produced the smallest normal value.

On macOS 26.7.5 arm64, Rust 1.98.0 release, rebuilt the [walkthrough](../../examples/stereo-gain/README.md) outside the workspace using local Git pins at this revision. Direct render and recall passed. With the same pinned patched CLAP validator as the [original failure](#walkthrough-clap-fuzz-failure), all four `fuzz --reproduce` seeds passed, `validate` passed 35 with nine skipped and no warnings or failures, and `fuzz -j2 -d5s` completed successfully. This covers the packaged walkthrough, not an exhaustive input space. The [VST3 script](../../.github/scripts/check-vst3-validator.sh) passed the independent host checks, 51 validator self-tests and 47 checks on each isolated bundle. Gain retained its intentional missing-bypass warning. No DAW or live device was exercised.

Compared the actual routed f64 path before (`d511e8d`) and after the fix on the M3 Max, AC power, release defaults. Ran six pairs of [`--measure-held` processes](#shared-held-gain), alternating binary order. These are medians of the paired percentage changes in the `Routed` batch medians, not comparisons with the per-frame control. Positive means slower.

| Frames | No edits | Sparse | Full |
| ---: | ---: | ---: | ---: |
| 8 | +0.1% | −0.4% | +1.4% |
| 32 | +2.9% | +1.6% | +1.4% |
| 64 | +1.9% | +2.9% | +1.2% |

Individual pair changes ranged from −2.9% to +5.1%. Eight of nine ranges crossed zero; the eight-frame full case ranged from +0.3% to +2.4%. Empty clock p99 was 42 ns, maximum 10,459 ns. Keep the output check for the reproducible numerical failure. This measures ordinary inputs, not the cost of subnormal arithmetic itself.

Rust checks passed: 532 default and 556 all-feature workspace tests, 371 all-feature release DSP/runtime tests, 12 mixed example tests, 93 focused parameter and composition regressions, three main-only CLAP tests and 20 isolated VST3 tests. Workspace formatting and warning-denied Clippy passed on Rust 1.98.0 and stable.

## Realtime allocation and performance

The [test allocator](../../crates/test-support/heap.rs) counts Rust allocations and frees on the measured thread, including zeroed allocation and reallocation. It does not measure host or OS allocations, other threads, locks, work bounds or deadlines. Keep setup, state decoding and teardown outside the measured callback. Check rejection and first use, not just steady state.

The manual [useful-DSP benchmark](../../crates/chassis-clap/benches/adapter_overhead.rs) shares its [workload](../../crates/chassis-clap/benches/support/workload.rs) with [committed equivalence tests](../../crates/chassis-clap/tests/benchmark_workloads.rs):

```sh
cargo bench -p chassis-clap --bench adapter_overhead --locked -- --verify-only
cargo bench -p chassis-clap --bench adapter_overhead --locked
```

It compares bare trusted kernels, direct runtime and actual CLAP process calls, each with shared frame-major control evaluation or independent per-channel cursor bundles. Useful DSP applies gain, wet/dry and linked ducking with three globally modulated floats. Bare kernels evaluate and retain the same stepped controls inside timing but omit framework admission/publication services; they are not a pre-expanded-curve floor. Every path includes identical main-input refill and rendered-output consumption. Setup and independent audio/state equivalence checks are outside timing.

The primary matrix is stereo main plus stereo sidechain, separate buffers, 32/128/512 frames, `f32`/`f64`, and 0/12/64 combined base/modulation events. Focused 128-frame, zero/bound-event cases add mono, mono sidechain, no sidechain, eight discrete main channels and exact reciprocal in-place pairs. Without a sidechain, the detector uses linked main input. Different detector/topology cases are not isolated adapter-only comparisons. Invalid raw aliases remain rejection tests, not useful-DSP timing workloads.

Report the compiler, profile, hardware, power state, matched revisions and repeat variation. Each row reports percentiles of 24 batch averages, not individual callbacks. Compare only after all 228 preflights pass. Measure ramps separately; this workload measures steps and modulation.

## External effect authoring trial

At `f985e96` on macOS arm64 with Rust 1.101.0, two temporary Cargo roots used the public Git pin without patches. The DSP adapted [embedded gain](../../crates/chassis-runtime/examples/embedded_gain.rs) to multiply by squared gain. The [export](../../examples/clap-conformance/src/lib.rs) pattern required a second processing implementation for f32 alongside the direct f64 path. The DSP stayed independent of CLAP.

A disposable C host using CLAP 1.2.6 headers loaded the packaged binary. Its first call supplied only one stereo input and returned `CLAP_PROCESS_ERROR`. The audio ports extension reported two inputs and one output. Supplying a silent stereo sidechain resolved the error. The validator alone did not exercise this consumer mistake.

At 48 kHz the direct and exported f64 paths both received four frames of (+1, −1), with gain set to 0.5 at frame 2. Both returned left [1, 1, 0.25, 0.25] and its negative on the right. Each saved its own state after processing and restored it into a fresh instance. All four reopened frames were (+0.25, −0.25) without new events. This checks output, not interchangeability of serialized bytes.

The workflow's patched validator at `b2f1d9b79b1d264a5747f46707d72b1aa40a02ef` reported 35 passed, 9 skipped, no failures or warnings. No DAW scan, live playback, f32 comparison or other platform was tested.

### Linked stereo transform

The [compressor](../../crates/chassis-runtime/examples/embedded_compressor.rs) replaced manual channel collection with `try_map_stereo`. Its old in-place fallback assumed matching input and output lane numbers. The [endpoint probe](../../crates/chassis-runtime/tests/audio_endpoint_runtime.rs) uses sums and differences to distinguish crossed input/output lanes from ordinary reordering. Mixed split/in-place and fully crossed views produced the expected channels. Zero frames succeeded, an active sidechain was rejected without writes, and a transform error retained only the earlier complete frames. The failed activation refused the next call.

All nine release compressor tests passed, including standalone history, wet automation, reset and reordered split/separate views. The heap probe detected no allocation or release during the measured processing calls. The release endpoint and realtime allocation suites also passed. These checks do not establish callback deadline headroom. Both workspace suites passed (509 default, 533 all features), as did formatting, all-target all-feature Clippy, cargo-deny and cargo-machete.

### CLAP audio port preflight

At `a3a32a8` on macOS arm64 with Rust 1.98.0, the [main-only test](../../crates/chassis-clap/tests/host_main_only.rs) omitted the mapping override. Host-free validation returned `UnknownMappedPort` for `audio.sidechain` with a `STEREO_MAIN_AUDIO_PORTS` hint. The test host rejected the same export. The corrected [walkthrough](../../examples/stereo-gain/plugin.rs) passed before packaging in an isolated Cargo project. Host-free checks also accepted the default sidechain, output-only instrument and event-only MIDI declarations. [Custom mapping tests](../../crates/chassis-clap/src/audio.rs) preserved reciprocal IDs 17 and 42, rejected nonreciprocal pairs and rejected structurally valid mono ports under the stereo-only policy.

The adapter library and four focused integration suites passed 107 release tests. Workspace tests passed (560 default, 587 all features), as did warning-denied runtime and adapter rustdoc, Ruff, cargo-deny and cargo-machete. Formatting and warning-denied all-target all-feature Clippy passed on Rust 1.98.0 and 1.101.0. The [unchanged M4 consumer](#sdk-upgrade-rehearsal) built and packaged against the new revision, restored its baseline state and produced identical canonical bytes.

The [pinned validator](../../.github/workflows/clap-conformance.yml) reported no failures. Passed/skipped: conformance 35/9, delayed 32/11 with one warning, note 37/7, MIDI 34/10, isolated conformance and stereo gain each 35/9. The delayed probe’s `process-audio-denormals` timing ratio was 3.89× during concurrent qualification. Five isolated repeats each reported 33/11 without warnings. The cause was not established. Bounded fuzz passed on the four workspace packages and stereo gain; the walkthrough’s four deterministic seeds also passed. No DAW or deadline qualification.

### Main-only stereo effect

The [gain](../../crates/chassis-clap/tests/host_main_only.rs) and [compressor](../../crates/chassis-runtime/examples/embedded_compressor.rs) now use one schema constructor instead of selecting port descriptors and building an enumerated policy separately. The gain export selects a shared two-port mapping instead of spelling out two reciprocal bindings. The adapter rejected the default mapping's undeclared sidechain. Existing sidechain and dynamic schema tests remained green.

[Control tests](../../crates/chassis-runtime/tests/parameter_control.rs) resolved one static float declaration against reordered controls with a dynamically supplied new label. The dense index changed; saved state followed the key. A second instance kept its default. Invalid metadata, missing keys and wrong types failed during setup. The declaration removes repeated type selection, not the lookup at activation.

The release gain example rendered and reopened, nine release compressor tests and both release in-process gain tests passed. Workspace suites passed (512 default, 536 all features), as did formatting, all-target all-feature Clippy, runtime and adapter rustdoc, cargo-deny and cargo-machete. No packaged plug-in or DAW was tested for this change.

The [in-process CLAP entry test](../../crates/chassis-clap/tests/host_main_only.rs) advertised one stereo main port per direction, ID 0 in each direction, reciprocal in-place pairing and 64-bit support. At 48 kHz, direct in-place and CLAP separate-buffer processing matched the expected samples in each precision. Both changed gain at frame 2 of 4, saved after deactivation and reopened their own state in fresh instances. The recalled gain applied from the first frame without new events.

With δ = 3 × 2⁻²⁷, the f64 input magnitudes were 0.875 + δ and the target gain was 0.5 + δ. Both perturbations survived in f64. In f32 the input magnitude was 0.875 and the coefficient rounded to 0.5 before multiplication, giving exactly 0.4375. Rounding only the product would give the next higher f32.

### First stereo plug-in walkthrough

On macOS arm64, the [walkthrough](../../examples/stereo-gain/README.md) built in a fresh directory against Git pin `a797b0e`. The direct dependency tree contained only the consumer and `chassis-runtime`. A second temporary project substituted the linked compressor with attack 0 ms, release 100 ms, threshold −18 dBFS and ratio 4:1. It added only `chassis-dsp` to the direct dependencies and used f64 detector arithmetic for both sample representations.

A disposable C host using CLAP 1.2.6 headers loaded each packaged executable. Both advertised one stereo main port per direction, reciprocal pairing and 64-bit support. At 48 kHz, a four-frame block set gain or wet mix to 0.5 at frame 2. Both packages matched their direct references in f64 and the f32-rounded expectations for these inputs. Fresh instances restored each package's own saved control without new events. For compression, a right-channel peak at frame 0 affected wet output after two dry frames. No DAW was used.

The workflow's patched validator at `b2f1d9b79b1d264a5747f46707d72b1aa40a02ef` ran 44 tests per package:

- Gain: 34 passed, 9 skipped, one denormal timing warning. Three repeats on the same binary each passed 35 with 9 skipped. This does not establish a performance bound.
- Compressor: 34 passed, 9 skipped, one failure. `process-varying-sample-rates` requested 768,000 Hz and activation rejected it under the [8–384 kHz detector contract](dynamics.md). This package did not pass validation.

The [workspace host fixture](../../crates/chassis-clap/tests/host_main_only.rs) compiles the three gain sources directly. All three release tests passed, as did both workspace suites (513 default, 537 all features), formatting, all-target all-feature Clippy, cargo-deny and cargo-machete. The external packaging steps, package-level sample comparison and compressor substitution were manual checks.

### Compressor rate qualification

On macOS arm64, two fresh Cargo roots built the same temporary dual-precision compressor export against local Git revisions `3a1b9f0` and `4aed1a7`. The first reproduced the 768 kHz failure. The second passed 35 checks with 9 skipped, no warnings or failures. The [pinned test](https://github.com/free-audio/clap-validator/blob/b2f1d9b79b1d264a5747f46707d72b1aa40a02ef/src/tests/plugin_instance/processing.rs#L341-L345) also requests 1,234.5678 Hz after 768 kHz, below the old minimum. Neither rate is rounded or clamped.

The validator uses default parameters (dry here). Separate release tests checked wet [detector timing](dynamics.md), finite output and direct runtime retry after rejection (7 dynamics and 10 embedded compressor tests). Workspace tests passed (515 default, 539 all features), as did formatting, all-feature all-target Clippy, cargo-deny and cargo-machete.

### Headless CLAP candidate at 4aed1a7

A clean macOS arm64 checkout used Rust 1.98.0 and the [workflow](../../.github/workflows/clap-conformance.yml) packaging commands with the patched validator above. Each run had 44 checks and no failures or warnings:

| Package | Passed | Skipped |
| --- | ---: | ---: |
| Conformance | 35 | 9 |
| Delayed | 33 | 11 |
| Note | 37 | 7 |
| MIDI | 34 | 10 |
| External conformance consumer | 35 | 9 |

All four workspace packages completed bounded fuzzing (`-j2 -d5s` each). These checks do not qualify a DAW, another OS or callback deadlines.

## CLAP conformance

The [workflow](../../.github/workflows/clap-conformance.yml) builds and packages the effect, delayed effect, instrument and MIDI processor. It validates all four packages and runs a five-second, two-worker fuzz pass on each. It also runs the direct DSP examples outside the workspace, validates a separately packaged Git consumer and checks the [stereo gain walkthrough](#external-walkthrough-gate). A validator pass does not establish DAW behavior.

### External walkthrough gate

After building the [patched validator](#validator-source-and-local-fix), run from the checkout root:

```sh
RUSTUP_TOOLCHAIN=1.98.0 python3 .github/scripts/check-external-clap.py \
  --walkthrough --validator target/clap-validator/bin/clap-validator
```

The [script](../../.github/scripts/check-external-clap.py) reads the three committed [walkthrough files](../../examples/stereo-gain/README.md) from local HEAD, not working-tree edits. It creates two temporary Cargo roots outside the checkout. The direct program must resolve only the pinned runtime and complete render and state recall. The export must resolve the adapter, runtime and vendored Clack from the same local Git revision. The native packager stages a macOS bundle or a Linux/Windows file without installation. The four [regression seeds](#walkthrough-clap-fuzz-failure), standard validation and a fresh five-second two-worker fuzz run all target that same package.

At `8de2c43`, a clean depth-one clone on macOS arm64 passed all four replays, standard validation (35 passed, nine skipped, no failures or warnings) and fresh fuzzing. With the new script against `117f25c`, the first seed reproduced subnormal output and the command exited nonzero before further checks. Both paths cleaned up their temporary consumer. The existing external conformance package and [M4 state comparison](#sdk-upgrade-rehearsal) also passed locally against `294c12d`. Ruff and Arbitre passed; ShellCheck was unavailable. These results do not cover hosted jobs, Linux, Windows or live hosts.

### Validator source and local fix

The qualification tool remains `clap-validator` 0.4.1 at `b2f1d9b79b1d264a5747f46707d72b1aa40a02ef`, with the reviewed [global-modulation patch](../../vendor/clap-validator/global-modulation.patch). The pin's [`ParamFuzzer::generate_event`](https://github.com/free-audio/clap-validator/blob/b2f1d9b79b1d264a5747f46707d72b1aa40a02ef/src/tests/rng.rs#L863-L891) constructs base-value events containing signed modulation amounts. For a `0..1` gain this sends invalid negative base values; strict plugin rejection correctly fails the unmodified `param-fuzz-modulation` test. Do not loosen parameter admission or exclude that test to compensate.

That patch changes only the global modulation branch's event variant, C struct/header, and amount field, plus a focused seeded regression that fails the original generator. It does not change assertions, ranges, test selection, or production code.

Native-note qualification exposed a second generator defect: tuning was sampled from `-128..=128` instead of CLAP's `-120..=120`, and volume admitted zero despite `0 < x <= 4`. The [native-note range patch](../../vendor/clap-validator/native-note-ranges.patch) corrects only these bounds and adds a fixed-seed 20,000-event domain regression. It fails the original code on tuning `127.85912075812644` and passes the correction. Strict plugin validation remains unchanged; no validator test is excluded or weakened.
MIDI 2-only ports exposed a third generator defect: the legacy generator can select a port supporting neither native notes nor MIDI 1 and exhaust its 1,024 retries on inapplicable parameter events. The [port-selection patch](../../vendor/clap-validator/midi2-port-selection.patch) selects only ports for which it can generate note traffic, retaining original host indices. Its seeded regression fails the previous generator's panic and covers MIDI 2-only and interleaved mixed configurations. This adds no UMP or SysEx generation; actual-entry tests must establish that fidelity separately. All three patches retain upstream MIT terms and the original license notice; the tool does not ship in plugin artifacts.

[The installer](../../.github/scripts/install-clap-validator.sh) fetches the exact workflow pin, requires all three patches to apply, runs all binary unit regressions on Rust 1.98.0, and installs into `target/clap-validator/bin` without replacing the user's CLI. All three platform jobs call that same executable for validation and fuzzing. Re-audit and remove each patch when a pinned upstream replacement corrects its generator.

### SDK upgrade rehearsal

Linux Rust CI rebuilds the unchanged `90dd4b6` consumer against HEAD, checks direct restore, compares both writers' canonical CHSS bytes for the same edit and packages the old export. It requires local Git history. Run it from a full checkout:

```sh
RUSTUP_TOOLCHAIN=1.98.0 python3 .github/scripts/check-external-clap.py \
  --baseline 90dd4b6cc9751990d5ec5568f431a52348c5237c --compare-state
```

Treat a failure as a compatibility review, not an instruction to move the pin. The byte comparison is stricter than backward reading. An intentional writer change needs its own format decision and retained reader fixture. This sample does not cover every public API or commit to pre-alpha compatibility.

Locally on macOS arm64 against `b1fe46a`, both writers agreed and the old consumer restored the expected audio. Adding `--validator target/clap-validator/bin/clap-validator` passed 35 checks with 9 skipped and no warnings or failures. The separate default core suite passed 333 tests and the all-feature workspace passed 539. The isolated VST3 probe passed 13 tests plus its C++ restore check; no VST3 module was loaded.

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

## Candidate compatibility review

**Rust source.** On macOS arm64 with Rust 1.98.0, both default and all-feature builds at `ddda1d7` passed warning-denied rustdoc and visibility lints. The documented traits match the [implementor inventory](sdk-baseline.md#rust-source-boundary). The runtime has four non-exhaustive diagnostic enums and three other non-exhaustive enums: `ChannelLayout`, `AudioIoPolicy` and `EventDialect`. A separate Cargo root pinned to that commit exhaustively matched `InstanceProcessError`, `PreparationError` and `ClapControlError` in both configurations. Enabling `shared-preparation` added `rtrb` to the otherwise dependency-free runtime and exposed `PreparedPublisher`, `PreparedReturn` and `attach_prepared_publisher`. The consumer matched both return paths. This checks the proposed boundary, not source compatibility with arbitrary earlier snapshots.

**Saved state.** The [128-byte preset](../../examples/clap-conformance/dsp/qualification/trim-v1.chss) came from `cargo +1.98.0 run --locked --release -p chassis-conformance-dsp --example embed -- --save PATH` at `ddda1d7`. Keep these bytes independent of the current encoder. The [regression](../../crates/chassis-clap/tests/exported_bypass.rs) added at `aac7ac3` checks byte-identical direct and CLAP round trips, gain 0.25 without new events, then a CLAP step to 0.75 at frame four. This complements the [migration and rejection fixture](#historical-chss-restore-and-bounded-fuzz--2026-11-30); neither establishes a released schema.

The [independent v1 wire test](../../crates/chassis-runtime/tests/state_golden.rs) passed against both `ddda1d7` and `9bed113` on Linux x86-64 with Rust 1.98.0. It checks the seven value tags, their payloads and the proposed default limits. In a disposable `ddda1d7` build, swapping the signed and unsigned tags in both reader and writer still passed the all-values round trip but failed the independent byte check.

**Host identity.** The actual trim and delay entries now check [stereo port IDs, main/sidechain roles and reciprocal in-place pairs](../../crates/chassis-clap/tests/support/effect_ports.rs). Parameter checks cover Mode 7001, Trim 7002, Bypass 7003 and Long Delay 0, including plain ranges, defaults and flags. On Linux x86-64, Rust 1.98.0 passed 395 default workspace tests, the separately selected exhaustive Loom model and both affected test binaries with all features. On macOS arm64, strict-provenance Miri passed the preset and delay reset cases.

### Historical CHSS restore and bounded fuzz — 2026-11-30

The [actual-entry regression](../../crates/chassis-clap/tests/host_state_policy.rs) loads the unchanged [CHSS v1 fixture](../../crates/chassis-runtime/tests/fixtures/state-v1.chss) from `5512ae9` via `InstanceRuntime::apply_state_bytes` and through the CLAP state extension on an activated instance. Both migrate the component schema from 1 to 2, renaming `parameter/old_gain` to `parameter/gate` at 0.25, and save identical current bytes. Both reject unsupported envelope versions, other component identities, newer component schemas, and out-of-range replacements without changing the accepted save. The direct runtime additionally checks the error phase, and the activated CLAP test checks the visible value after each rejection. Changing the migration to match the wrong old key makes the test fail.

The [decoder workspace](../../tools/chss-fuzz/README.md) exercises raw inputs and mutated near-limit documents separately. At `ddda1d7` the two macOS arm64 ASan runs completed 25,582,378 raw inputs and 323,822 recipes in 181 seconds each (Rust nightly `4d56d8a174`, cargo-fuzz 0.13.2). Neither crashed or failed its assertions. This is bounded evidence, not a compatibility guarantee.

## Cross-format differential gate

The [shared trim reference](../../crates/chassis-clap/tests/exported_bypass.rs) runs the conformance effect from the same CHSS preset through direct offline processing and the actual CLAP entry in offline mode. At 48 kHz it checks 16 f64 stereo frames under `8+8` and `3+4+4+5` partitions. The normalized ramp starts from `4/16` at sample −1 and reaches `12/16` at sample 7; the independent square-law gain table drives CLAP plain steps and predicts each output sample. The test also checks canonical state before and after the timed changes and reopens CLAP's saved bytes in a fresh runtime.

Run `cargo test -p chassis-clap --locked --test exported_bypass offline_and_clap_match_a_partitioned_trim_trajectory_and_state`. On macOS arm64 with Rust 1.98.0, both paths and both partitions matched bit-for-bit. Replacing the normalized ramp endpoint with a step failed at sample 1 despite preserving the endpoints. CLAP's dense steps are reference input for this short test, not native ramp support or a production translation strategy. This is in-process evidence only; it does not test a VST3 wrapper, DAW, or device stream.

When another adapter is selected for supported deployment, render the same deterministic product state + input + automation/events through the supported formats and compare audio, state, identities, port configuration, automation timing, latency/tail, and editor-visible parameter semantics where implemented. This gate qualifies those adapters; it does not require adding VST3/AU or an editor to stabilize the initial core. Use bit-exact comparison for framework-only deterministic behavior when possible and explicit tolerances only where semantics require them.

### Standalone macOS output probe

Run `RUSTUP_TOOLCHAIN=1.98.0 bash tools/device-probe/run.sh` on a Mac with an available default output. The [Core Audio driver](../../tools/device-probe/output.c) reads the output rate and maximum slice size, requests two planar f32 client channels and clears both after rendering. It does not open an input, change hardware settings or play the test signal. CI links the driver with `--build-only` and separately tests synthetic callback partitions without hardware.

The [Rust fixture](../../tools/device-probe/src/lib.rs) loads the shared trim preset, places the first three signal frames at the end of the first device block and continues the normalized ramp in the next block. Each callback processes its full frame count. Only the 16 signal frames are captured, before silencing. The second run opens a fresh unit and stops it after the first processed block, then resumes the same activation. The application timeline pauses during that stop; each start establishes a new device sample-time origin. After disposal, the control thread checks both channels against the independent gain table and both offline partitions, checks final CHSS bytes and reclaims the runtime. The dyadic inputs and gains are exactly representable in f32.

`cargo test --release --locked --manifest-path tools/device-probe/Cargo.toml` covers single-frame and varying block sizes. The Rust-only test also passed strict-provenance Miri (`4d56d8a174`); it does not run the native driver or standalone allocator counter.

### VST3 parameter queue probe

Run the [isolated queue probe](../../tools/vst3-probe/README.md) with `cargo +1.98.0 test --release --locked --manifest-path tools/vst3-probe/Cargo.toml`. The Rust host fixture implements `IParamValueQueue`; the projector reads it through a borrowed VST3 vtable. It renders the shared CLAP/offline trim reference bit-for-bit under both partitions and matches canonical CHSS. A second sequence checks multiple slopes, an adjacent-sample jump, a carried −1 anchor, and an empty-queue hold at an absolute tolerance of `8 × f64::EPSILON` on this fixture's samples. That tolerance is not a guarantee for other workloads.

### VST3 audio processor probe

The [process cases](../../tools/vst3-probe/tests/support/processor_cases.rs) call the actual `IAudioProcessor` vtable through a local Rust host. They negotiate offline stereo f64, reject f32, enforce the setup frame limit, and pass host-owned `ProcessData`, audio buses and `IParameterChanges`. Both block partitions match the shared output bit-for-bit with either disjoint or exact in-place buffers and save the expected canonical runtime state. Successful calls in that matrix had zero measured calling-thread allocations and deallocations.

The process cases do not qualify the full `IComponent` lifecycle, bus layouts beyond stereo, zero-frame flush, cross-thread host behavior, deadlines, a C++ host, a DAW, or a packaged VST3.

### VST3 state stream probe

The [state cases](../../tools/vst3-probe/tests/support/state_cases.rs) save completed DSP state through `IComponent::getState` and partial `IBStream` writes, load the same bytes through short reads into a fresh component, and verify canonical bytes and bit-exact recalled gain. This is inactive load and serialized save only; an active load is refused before touching the stream.

### VST3 native host restore probe

Run `RUSTUP_TOOLCHAIN=1.98.0 bash .github/scripts/check-vst3-native-host.sh`. The [C++ host fixture](../../tools/vst3-probe/tests/native-host.cpp) uses Steinberg's pinned interface headers, queries the Rust component for `IAudioProcessor`, and calls the actual VST3 state, controller, queue, and processing vtables. The host sends one CHSS preset to `IComponent::setState` and `IEditController::setComponentState` through short reads. It takes its starting position from `getParamNormalized`; a failed controller restore leaves that presentation unchanged.

The processor computes the same representative off the callback at activation. It is a new source origin agreed for this restore, not reconstructed provenance. Event-free output and CHSS remain exact at plain gain `0.3`, which does not survive a normalized round trip under this mapping. The first ramp contains only a point at sample 3. The fixture checks both stereo outputs against a normalized interpolation from sample −1 followed by square-law mapping (absolute tolerance `4e-16`). The next implicit ramp starts from the first completed endpoint, not the restore seed. The final CHSS matches the expected plain endpoint byte for byte.

This is an in-process C++ host, not a Steinberg validator or DAW. It controls restore order and agrees to start automation from the controller presentation. Whether a real host follows that order or supplies a different automation origin is still untested. The fixture bypasses unrelated component lifecycle calls, and does not qualify cross-thread handoff, active recall, or package loading.

### VST3 offline module

At `4467e58` on macOS 26.7.5 arm64, Rust 1.98.0, the [native check](../../.github/scripts/check-vst3-native-host.sh) passed both the linked restore case and the [standalone C++ host](../../tools/vst3-probe/tests/package-host.cpp). The latter loaded the temporary bundle through CoreFoundation, found both classes through the factory, rejected unknown classes and unsupported interfaces, and exercised independent instances. After the last COM releases returned zero, bundle exit succeeded and CoreFoundation reported the executable unloaded.

- The host rejected premature activation and a 513-frame setup, then negotiated 512 frames. It verified a full disjoint block and four-frame in-place blocks. Omitting the disabled auxiliary bus or sending an out-of-range point failed without modifying audio or silence flags. A nested save was refused without failing the outer save.
- Component and controller read the [direct program's](../../tools/vst3-probe/examples/reference.rs) CHSS at plain trim `0.3`. Event-free output and saved bytes were exact. A point at sample 3 ramped from the recalled coordinate to `0.5` in the normalized domain. Direct and packaged renders each matched the square-law reference within `4e-16`. Saved endpoint bytes matched the direct writer. A new instance retained gain `0.25` even after a rejected truncated replacement.
- All 13 isolated Rust tests passed. The unchanged M4 consumer restored state, matched canonical bytes and packaged its CLAP export. After the test-only Clippy cleanup at `1139a93`, both workspace suites passed (515 default, 539 all features) and warning-denied workspace Clippy passed on 1.98.0 and stable.

This result covers the [offline fixture](../../tools/vst3-probe/README.md#loaded-modules) only. Linux has a scripted loader but was not run locally. No Steinberg validator, DAW, realtime, or general VST3 compatibility claim follows.

### Dual-precision VST3 package

At `e950339` on macOS arm64 with Rust 1.98.0, the [standalone host](../../tools/vst3-probe/tests/precision-cases.hpp) checked all eight combinations of f32/f64, disjoint/in-place stereo and block lengths `[8, 8]` / `[3, 4, 4, 5]`. The [direct driver](../../tools/vst3-probe/examples/reference.rs) used one 16-frame block of plain steps per precision. The VST3 host instead supplied a normalized point at the ramp end or the last sample of a block that cut the ramp, then held without a queue. All samples matched the respective direct reference bit for bit. Both precisions wrote identical CHSS and a fresh instance reproduced the held endpoint. The [in-process CLAP test](../../crates/chassis-clap/tests/exported_bypass.rs) matched the same dyadic trajectory in both precisions and partitions.

The separate plain `0.3` case includes input `3/16`: rounding the gain before multiplication gives a different f32 result than narrowing the f64 product. The package matched the direct processor. Wrong-precision calls left audio and silence flags unchanged; the next valid call retained the prior gain. This is offline evidence, not a realtime or DAW result.

All 13 isolated tests and the linked C++ restore case passed, along with 515 default and 539 all-feature workspace tests. Formatting and warning-denied Clippy passed with Rust 1.98.0 and stable. The M4 consumer restored state, matched canonical bytes and passed CLAP validation (35 passed, 9 skipped, no warnings or failures).

### VST3 flush and bypass

At `d5d380d` on macOS arm64 with Rust 1.98.0, the [standalone host](../../tools/vst3-probe/tests/precision-cases.hpp) exercised parameter-only updates with no buses and with zero-channel descriptors. Both f32 and f64 passed with trim first and bypass first. Duplicate queues, out-of-range points and an invalid offset left the previous saved state intact. The controller changed its own presentation without editing DSP; loading component state explicitly synchronized it.

A same-sample ramp endpoint and unbypass, followed by bypass mid-ramp, matched the [direct render](../../tools/vst3-probe/examples/reference.rs) sample for sample. Reopening the saved bytes restored bypass and the completed trim. Flushing only bypass off exposed the held gain. The separate linked C++ restore check passed.

All 14 Rust probe tests passed. A processor that fails on its second invocation still completed the first audio block after a flush. The flush and maximum mixed-queue projection recorded no calling-thread heap traffic in those tests. This does not qualify the module's mutex or concurrent state handling for realtime use.

Workspace tests passed (515 default, 539 all features), as did formatting and Clippy on 1.98.0 and stable, cargo-deny and cargo-machete. The M4 consumer reopened unchanged state, matched canonical bytes and passed CLAP validation (35 passed, 9 skipped, no warnings or failures).

### Concurrent VST3 save

At `ea913ec` on macOS arm64 (Rust 1.98.0), the [standalone host](../../tools/vst3-probe/tests/precision-cases.hpp) paused the processing thread while it was fetching the second queue. An active save completed with the previous flush's state. A second save paused after a short write and resumed only after the audio block changed both trim and bypass. Its bytes still matched the previous state and reopened dry in a fresh instance. The next save matched the new direct reference. Both queue orders and both precisions retained the unexposed nondefault mode. Nested save and active load attempts failed without disrupting the block.

The linked restore case, 14 release probe tests, 515 default and 539 all-feature workspace tests passed. Formatting and warning-denied Clippy passed on 1.98.0 and stable; dependency checks passed. The unchanged M4 consumer restored baseline state and matched canonical bytes. CLAP validation passed 35 checks with 9 skipped and no warnings or failures.

These forced overlaps test progress and snapshot consistency, not callback deadlines, active replacement, general thread safety or DAW support.

### VST3 active replacement

At `56544b0` on macOS arm64 (Rust 1.98.0), the [standalone host](../../tools/vst3-probe/tests/precision-cases.hpp) paused an older block while it fetched queues. Two complete loads saved immediately; a truncated third load failed without changing the second. The older block finished with its original audio and did not overwrite the replacement. The next implicit ramp matched the direct reference across both precisions, layouts and schedules, including retry after a rejected block. The host checked flush precedence, unexposed mode, fresh recall and deactivation with an unconsumed preset.

All 16 release probe tests passed, including repeated identical preset values, signed zero and a calling-thread heap check of scalar adoption, anchor lookup and publication. The linked restore test passed. Workspace tests passed (515 default, 539 all features), as did formatting and Clippy on 1.98.0 and stable, cargo-deny and cargo-machete. The unchanged M4 consumer restored baseline bytes and matched canonical output. CLAP validation passed 35 checks with 9 skipped and no warnings or failures.

This is [fixed-effect state ordering](../../tools/vst3-probe/README.md#active-state-ordering), not realtime callback, resource replacement or DAW qualification.

### VST3 callback ownership

At `9c49a6e` on macOS arm64 with Rust 1.98.0, the [independent host](../../tools/vst3-probe/tests/precision-cases.hpp) attempted process, stop and deactivation both inside a queue callback and from another thread while that callback was paused. All three operations failed without changing the competing block's samples or silence flags. The original block still matched the direct render. Both precisions and layouts passed, including ordered stop, deactivation, reactivation, release and module unload.

The [instrumented component tests](../../tools/vst3-probe/src/component/tests.rs) used the same COM implementation with a test-only processor wrapper. The calling-thread allocator recorded no allocations or frees for start, a 512-frame f64 in-place block with 1,024 points, a full-budget flush, returned DSP failure, failed retry, stop and refused restart. An injected panic returned an ABI error without committing output. Panic machinery was not measured for heap traffic.

Normal and failed processors and the captured panic payload were destroyed on the thread calling deactivation, not on the worker that processed and stopped. A fresh activation succeeded after failure. When the test skipped teardown after a panic, the final COM release reclaimed the abandoned activation on the releasing thread. Keeping that release off audio is a host obligation. These checks do not prove callback deadlines or general plug-in safety.

Four library tests and 16 queue-target tests passed in release mode (one shared publication case), plus the linked C++ restore check. Workspace tests passed (515 default, 539 all features), formatting and warning-denied Clippy passed on 1.98.0 and stable, and dependency checks passed. The unchanged M4 consumer restored baseline state, matched canonical bytes and passed 35 CLAP validator checks with 9 skipped and no warnings or failures.

### VST3 processing modes

At `c074011` on macOS arm64 (Rust 1.98.0), the [direct driver](../../tools/vst3-probe/examples/reference.rs) agreed across realtime, buffered realtime and offline processing for each precision. The [standalone host](../../tools/vst3-probe/tests/precision-cases.hpp) matched the audio and CHSS references for all six setup combinations. Realtime and prefetch alternated mid-ramp. Entering or leaving offline mode succeeded after stop, deactivation and new setup. Unknown modes and incompatible audio and flush calls failed without committing automation. Split blocks, both layouts, bypass, concurrent state access, overlap rejection, recall and unload passed.

The [instrumented component](../../tools/vst3-probe/src/component/tests.rs) observed the requested mode inside DSP, including prefetch as `BufferedRealtime`. All three modes passed the f64 512-frame, 1,024-point heap and failure checks described [above](#vst3-callback-ownership). No deadline or device measurements were made. Mode negotiation is not VST3 validator or DAW qualification.

Four library and 16 queue-target tests passed, plus the linked C++ restore case. Workspace tests passed (515 default, 539 all features), as did formatting and warning-denied Clippy on 1.98.0 and stable, dependency checks and Arbitre without ShellCheck. The unchanged M4 consumer restored baseline state and matched canonical bytes. CLAP validation passed 35 checks with 9 skipped and no warnings or failures.

### Steinberg VST3 validator

At `452f544` on macOS 26.7.5 arm64, Rust 1.98.0, Apple Clang 21.0.0, CMake 4.5.2 and Ninja 1.13.2:

```sh
RUSTUP_TOOLCHAIN=1.98.0 bash .github/scripts/check-vst3-validator.sh
```

The [driver](../../.github/scripts/check-vst3-validator.sh) builds unmodified [SDK 3.8.1 build 84](https://github.com/steinbergmedia/vst3sdk/tree/3cdf9ca5d1f5b1b21e0a86832aa4abe55607bd96) with its pinned base `fcf9da0`, CMake `054c914`, interfaces `4f547e8` and public SDK `586dc5e`. The validator passed 51 self-tests. The same temporary bundle passed the independent C++ host and the validator's default suite: **47 passed, 0 failed**, without suite filters, setup/teardown failures or incorrect silence flags. The tool build emitted upstream conversion and deprecation warnings. The validator reports unsupported mono arrangements and optional interfaces. Its [bus scan](https://github.com/steinbergmedia/vst3_public_sdk/blob/586dc5e6c8012c3e4b01c79389375cbe96bdb1da/source/vst/testsuite/bus/scanbusses.cpp#L78) prints the default-active constant rather than testing the flags; the independent host checks the actual auxiliary flag.

The baseline at `54dbe59` reported 7 passed, 1 failed and 39 further setup failures after same-object reinitialization failed. Fixing lifecycle reuse exposed 15 passed, 2 failed and 30 setup failures. Allowing the requested 8,192 frames yielded 46 passed and 1 bus activation failure, with two teardown failures and two silence diagnostics outside the totals. The final adapter accepts repeated inactive deactivation, routes active auxiliary inputs, allows an omitted inactive trailing bus and computes per-lane silence from completed output.

The instrumented component verified both auxiliary lanes at 8,192 frames and 16,384 points in all three modes, retaining the [heap and failure checks](#vst3-callback-ownership). Four library and 16 queue-target tests, linked restore, workspace tests (515 default, 539 all features), isolated core tests (333), formatting and Clippy on both toolchains, dependency checks and Arbitre without ShellCheck passed. The unchanged M4 consumer restored baseline state and matched both writers' bytes. CLAP validation passed 35 checks with 9 skipped and no warnings or failures.

This result covers one experimental effect, not a public VST3 SDK, DAW support or timing qualification.

### Two VST3 exports

At `a28695b` on macOS arm64 with Rust 1.98.0, the [validator driver](../../.github/scripts/check-vst3-validator.sh) passed 51 self-tests and **47/47 for each bundle**. Neither run reported setup, teardown or silence-flag errors. The validator warned that Stereo Gain has no bypass. This matches its schema; the bypass persistence cases report the missing parameter rather than testing bypass. The SDK build still emits compiler warnings.

The [independent host](../../tools/vst3-probe/tests/package-host.cpp) rechecked trim and loaded gain separately. Gain advertised one stereo input, one stereo output and one linear parameter (77). It rejected the trim bypass queue and trim state. In f32 and f64, realtime, prefetch and offline, a flush to 0.25, implicit ramp to 0.75 and step to 0.3 matched [direct per-sample steps](../../tools/vst3-probe/examples/reference.rs) across disjoint and in-place blocks. Canonical CHSS matched during processing and after stop. Active replacement and fresh recall reproduced the held output. This covers two unit-interval effects, not arbitrary state, host support or deadline performance.

Release probe tests passed (4 library, 16 queue), plus the linked C++ restore case. Workspace default/all-feature tests passed (515/539), as did 333 independent core tests. The unchanged [M4 consumer](#sdk-upgrade-rehearsal) restored baseline state and matched canonical bytes; CLAP validation passed 35, skipped 9, with no failures or warnings.

## Host matrix

The [candidate support boundary](sdk-baseline.md#compiler-targets-and-hosts) names the only DAW integration under review. Keep project and media from the writer build before claiming cross-build recall. A missing host run limits that claim; a reproducible runtime or adapter defect belongs in the corresponding headless tests.

### REAPER 7.86 candidate refresh

At `050e310` (code at `4aed1a7`), the full isolated smoke passed on macOS 26.7.5 arm64 with Rust 1.98.0 and MacBook Pro Speakers. REAPER 7.86 saved during playback and both active and preset projects contained canonical CHSS. In a second process all eight renders matched bit for bit: dry, automation, active, preset and compensated/uncompensated pairs at 48 and 96 kHz. Both DSP and state restart paths reported 64 → 128 → 64 samples on the same enabled FX. This qualifies the tested same-build CLAP fixtures, not cross-version recall, gapless restart or the temporary compressor export.

At `bda43eb`, the isolated [smoke below](#reaper-786-smoke--2026-11-30) passed on Mac15,9 (M3 Max, macOS 26.7.3 arm64, MacBook Pro Speakers) with Rust 1.98.0. Both active saves occurred at 0.246 s with canonical CHSS Trim 0.25. All eight reopened renders matched bit for bit, including both uncompensated controls. Both live restart paths reported 64 → 128 → 64 samples on the same enabled FX slot. This was a same-build check, not session upgrade or gapless playback evidence.

### REAPER 7.86 smoke — 2026-11-30

For window-free testing, use the Rust host fixtures (including `cargo test -p chassis-clap --locked --test host_restart --test host_state_policy`) and the pinned CLI validator. They exercise the actual CLAP entry but do not replace DAW qualification. The REAPER harness launches the GUI app from the CLI; `-noactivate` and `-nosplash` do not make it headless. Run it in a session where the windows will not interrupt active work.

Run the [manual smoke](../../tools/reaper-qualification/verify.py) in a logged-in macOS arm64 session with Python 3.10+, Rust and REAPER installed. Supply the name of an existing CoreAudio output device. The script builds and packages the release artifacts, uses a temporary `-cfgfile` profile and scans the temporary bundle directory. It does not install plug-ins or edit the usual REAPER profile. The active-save and live restart checks play a quiet test signal; no screen or keyboard automation is needed.

```sh
RUSTUP_TOOLCHAIN=1.98.0 python3 tools/reaper-qualification/verify.py \
  --output-device 'MacBook Pro Speakers'
```

Omit `--case` for the full smoke (two REAPER launches). The first process starts each case from an empty project, performs the live checks and saves projects. After it exits, Python checks the saved CHSS. A second process reopens the projects one at a time and renders with their saved settings. This separates saving from reopening, but cases within a phase share a process. Python verifies the case order and every rendered sample. Each phase has a 30-second budget per job plus 60 seconds for the initial scan. REAPER may display an evaluation prompt; the harness does not interact with it.

For both live restart paths in **one launch**, append `--case restart-dsp --case restart-state`. For a focused save/reopen round trip, select `--case active` (automation) or `--case preset` (state only).

Check dry and automated renders at 48 kHz, including the two active saves. Trim starts at 0.25 and steps to 0.75 and 0.5 at frames 24,000 and 36,000. At 48 and 96 kHz the compensated sum must equal twice the dry signal. Disabling compensation must instead expose 64 or 128 samples of delay. Both restart paths must change reported compensation from 64 to 128 and back during playback without replacing the FX slot. A stable slot does not prove native instance identity or uninterrupted audio.
