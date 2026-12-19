# Composition

Status: pre-alpha. Optional stereo composition over ordinary runtime instances. It does not own documents, timelines, transport or scheduling.

## Serial chain

`SerialChain` borrows active stereo instances and runs them in order. By default every stage exposes one active main stereo input and output with no sidechain or other active ports; an explicit sidechain constructor permits one designated stereo sidechain stage. All stages must share a sample rate. Setup allocates two sample scratch buffers at the minimum stage maximum frame count.

`process` takes one context per stage, so callers route timed edits explicitly. It validates block shape and scheduling mode before running the first stage. Stages receive disjoint input and output slices in scratch; caller audio changes only after every stage succeeds. A successful callback performs no allocation or deallocation.

Only an explicit `SerialChain::reset()` resets the borrowed instances. It visits each stage once in execution order, retaining completed controls, routes, sample scratch, rate, capacity and latency. Each runtime reset invalidates pending preparation and refreshes its tail snapshot. Work is one pass plus the individual reset costs. Reset does not seek, replay input, restore defaults or clear a restart request.

Exclusive borrows keep the checked activations under chain control. A poisoned chain rejects reset before touching any stage. A reset error or unwind stops the pass and poisons the chain: earlier stages stay reset, later stages remain untouched and a panicking hook ends the affected activation. Drop the chain and inspect the individual instances before recovery.

While holding the stage borrows the chain exposes [prepared timing](#prepared-timing) and `SerialChain::restart_requested()`. The latter checks at most one cached runtime flag per stage and stops on the first request. It includes requests from frozen controls. A poisoned chain reports false even if an earlier stage completed a request. Drop the chain to inspect or reactivate individual instances.

A chain-level shape error leaves histories unchanged and the chain usable. Once a stage runs, any admission or DSP error may follow earlier stage advancement, so the chain poisons itself and leaves caller audio unchanged. Drop it rather than retrying or assuming rollback. Panics propagate after the runtime marks that stage activation failed.

See [serial_chain.rs](../../crates/chassis-runtime/tests/serial_chain.rs), the runnable [serial_chain example](../../crates/chassis-runtime/examples/serial_chain.rs), and the [stereo chain fixture](../../crates/chassis-runtime/tests/support/linked_composition/chain.rs).

## Fixed stereo compensation

[`StereoCompensation<S>`](../../crates/chassis-runtime/src/composition/compensation.rs) is available without feature flags. For two paths at the same sample rate, choose the target latency in the caller. Construct with the path and target `LatencySamples` off the callback. A target below the path latency fails rather than advancing audio. Setup reserves one stereo ring of `target − path` frames, initially silent. Use sample types whose default is silence. Equal latencies need no ring storage. Retire storage off the audio thread.

Process after the path, leaving source placement and automation unchanged. `process_frame`, `process_in_place` and disjoint `process` share one cursor. All planes in a block must have identical lengths. Empty blocks and length rejection leave history and output unchanged. The caller bounds block length. Work is constant per frame without heap operations. Reset clears the ring in place in time proportional to the delay; it does not emit queued audio.

`delay()` is the **additional** latency. `compensated_tail(path_tail)` adds that delay to the complete path snapshot once, propagating infinity and reporting infinity on overflow. Continue feeding the path silence and passing its output through compensation to drain. Do not add the target latency again. The [independent inputs](#independent-callers) examples use this operation without activating another component or building a serial chain solely for alignment.

## Parallel stereo merge

The default runtime supplies a fixed dry/wet merge in [composition::parallel](../../crates/chassis-runtime/src/composition/parallel.rs). No publisher, delivery slot or queue dependency is needed. A `StereoMergePlan` owns one active main stereo wet instance, fixed scratch and dry delay storage matching that activation's latency snapshot. Its input feeds both branches and its output sums processed wet with compensated dry audio. The dry branch uses `StereoCompensation` from zero to the wet latency. Only after wet success does the merge advance the dry ring, summing into wet scratch before copying the result back. This needs one stereo scratch buffer, not a second dry copy.

Both `StereoMergePlan::tail()` and `StereoMergeAudio::tail()` report the larger of the completed wet tail and the dry delay. An infinite wet tail dominates. This snapshot includes compensation; it is neither a sum nor a countdown. A failed or inactive wet activation returns its lifecycle error instead of a stale bound. Reading the live endpoint never adopts a plan. After adoption even a rejected block leaves the new plan’s timing visible if its wet activation remains usable.

Forward `StereoMergePlan::restart_requested()` from an enclosing processor to report a wet restart request. Like the serial query, this reads runtime state without calling product hooks. Reset preserves a latched request; a failed activation reports false. These flags do not indicate processing success. Check process results separately.

`StereoMergeAudio::restart_requested()` reads only the live plan in constant time. Pending and stale plans have no effect. Adoption switches the query to the replacement even if block validation then fails. This does not revoke a request already latched by an enclosing runtime or change that runtime’s activation latency. The caller owns restart scheduling.

The `shared-preparation` feature adds [live replacement](../../crates/chassis-runtime/src/composition/parallel/shared.rs) around the same boxed plan and execution path. A replacement may change latency or tail but must preserve the wet activation's complete `ProcessConfig` and stereo profile. `StereoMergePublisher` issues explicit revision tickets and queues at most one complete plan. Publication is bounded and reuses the [prepared-resource protocol](../../crates/chassis-runtime/src/prepared/shared.rs), including its ticket gate and `PreparedReturn` ownership. Incompatible, busy, closed or stale results stay on the control side with the complete plan still owned.

`StereoMergeAudio::connect` creates one submission slot and one return slot. On each `process` call it adopts at most one current plan before validating the block, then runs the live plan. A stale queued plan returns unadopted. Adoption swaps both branches and compensation together and is not rolled back if the block fails. The callback moves plan storage into the return slot without destroying it; move the audio endpoint off callback before drop so live storage and any retained return are reclaimed there.

For a fixed plan, `StereoMergePlan::reset` calls the wet runtime's reset, then clears the dry stereo ring and rewinds its cursor. Work beyond the wet reset is proportional to twice the latency in samples. Storage, completed controls, latency and revision survive. A wet lifecycle error leaves dry history untouched; a wet hook panic propagates and invalidates the activation. Reset cannot revive it. This operation does not publish or adopt a replacement.

Replacement resets wet history and dry compensation. Callers may initialize a fresh wet instance's durable parameters before activation. This is not a seamless graph edit or history transfer.

Block-shape rejection or wet failure leaves caller audio unchanged and does not advance dry compensation. Wet failure can end the activation, leaving further calls failed until replacement. Dropping the audio endpoint closes publication.

## Control, note and sidechain routes

`ParameterRoutes` maps source `ParameterIndex` streams to explicit target stages and parameters. `SerialChain::with_routes` validates stage and target parameter indices at setup and allocates bounded per-stage event scratch. `process_routed` preserves source offsets and order, supports explicit fan-out, rejects duplicate or ambiguous routes, and rejects unrouted events or exhausted stage capacity before any stage runs. Manual per-stage contexts remain available.

`RoutedInstance` borrows one active runtime and maps explicit source note ports (including a `None` wildcard route) to a validated `Notes` input port. It preserves offsets, source order and note identity in fixed scratch. `process` and `process_with_output` reject unrouted or over-capacity notes before runtime processing. MIDI streams remain on the runtime's native process context.

`RoutedInstance::reset()` forwards runtime reset while retaining the validated destinations, event limit and scratch allocation. It does not synthesize note-offs or seek transport. The processor owns voice reset and its new tail bound. The next block remaps only its own notes. A failed activation cannot be revived.

`SerialChain::with_sidechain` and `SerialChain::with_routes(..., Some(stage))` route one caller stereo sidechain input to one stage with an active stereo sidechain port. Other stages stay main-only. Missing, unexpected, out-of-range or wrong-length sidechain input is rejected before processing.

## Execution boundary

Keep the existing stereo paths as specific conveniences. A compensated copy of one input is not a mixer for independent sources. Neither a serial chain nor a note remapper defines the port model for all processors.

### Prepared timing

`SerialChain::sample_rate()` and `max_frames()` report the common rate and minimum frame ceiling. Per-stage event budgets remain separate. `latency()` returns the checked sum of activation latencies in constant time. A sum beyond the runtime's u32 range returns `LatencyOverflow` without disabling processing. `tail()` reads at most one completed snapshot per stage without invoking processor hooks. A sum beyond u64 returns `TailLength::Infinite`. Neither query allocates. Both latency and tail return `Poisoned` after chain failure; the setup bounds remain inspectable.

For a serial path, sum conservative stage tail bounds under unchanged controls and resources, including each stage's delayed output **once**. Propagate an infinite bound; never wrap a finite sum. Read completed snapshots, not pending settings. A tail is a bound after input stops, not a countdown: a fixed delay can report the same value after every silent block. Freeze a drain budget at end of input, including the end of external sidechain input. Do not replenish it on each block. If a later change invalidates the bound, do not claim a complete drain. A caller limit is always a hard ceiling.

### Block delivery

[`RenderPlan::run`](../../crates/chassis-runtime/src/render.rs) schedules a half-open source range. Set the ceiling and latency from the active instance or chain. A finite list of requested block sizes can include zero; requests are capped at the ceiling and remaining phase length. Once exhausted, the driver uses the ceiling. Empty input does no work. The driver neither allocates sample buffers nor chooses a channel layout.

For each block, supply `input` (absolute source frames) or silence for an empty input with positive `frames`. Process once, discard `skip` leading frames, write the remainder to `output` (relative to the pass) and return the completed tail. Use `RoutedInstance::runtime()` to inspect timing while a note route holds the borrow. Keep the activation and latency fixed throughout a pass.

Check `RenderReport::status` before accepting an export. Cancellation between calls, cutoff, an infinite tail or a bound exceeding the original drain budget leave a valid prefix with consumed, drained and written counts. Processing and sink errors propagate immediately without rollback. See the [offline edit](../../examples/clap-conformance/dsp/examples/offline_edit.rs) for an in-place zero-latency caller and the [delayed preview](../../crates/chassis-runtime/tests/support/linked_composition/chain.rs) for separate input and output positions.

Keep manual contexts for callers with their own scheduler. Prepared routing translates addresses and checks capacity; it does not choose edits. Share block validation, stage execution and failure handling between manual and routed delivery. Do not add a method for each combination of streams. In particular, the current note adapter supplies empty parameter events; a caller needing simultaneous notes and automation must be able to preserve both in one runtime call, never advance the same block twice.

Use `RenderBlock::offset` for points and `RenderBlock::ramp` for inclusive plain or normalized segments. The latter delegates to `Ramp::project(source_start, offsets, segment, value)`. An independently scheduled caller passes a half-open range of valid offsets inside its block. The first offset maps to `source_start`; padding outside that range receives no points. For example, a source starting at frame 12 in offsets `5..8` maps frames 12–14 to offsets 5–7. Empty intersections emit nothing. A single covered sample emits one set; a longer intersection adds one linear endpoint. Projection uses constant storage and at most two source evaluations. Callers bound the evaluator, reserve event space and merge multiple segments in order.

A point on the next block boundary belongs to that next block. For a crossing ramp, evaluate the original segment at the first and last covered samples in its interpolation domain, not just at events inside the block. Follow the [parameter contract](parameters-state.md) for anchors, one-sample blocks and event capacity. Preserve coincident event order. The caller supplies source history and transport; slicing a block does not imply a seek or a new musical clock.

Reuse ordinary processing for input and silent drain. Report consumed input, presentation position and valid output frames separately, including on cancellation or cutoff. Buffer capacity and padding are not rendered duration. With the same history, source mapping, processing settings and events, a preview must match the corresponding crop of a latency-compensated full render. Trimming discards initial delayed frames from presentation; it does not shift input automation or add latency to the tail. No driver may infer rollback from unchanged output after a stage failure.

## Independent callers

For [mixed-rate sources](rate-conversion.md), the caller supplies converted PCM and accounts for converter delay once before applying processor timing. The runtime does not change sample rates.

The [aligned inputs example](../../crates/chassis-runtime/examples/aligned_inputs.rs) places two PCM sources on a common frame clock. A one-frame processor followed by two frames of compensation aligns with a three-frame processor. Gain changes apply before delay. The same adapter runs under `RenderPlan` and three-frame streaming calls, including a call crossing the source end. Only the caller knows placement, summing and the preview selection. This proves fixed-delay alignment, not a policy for arbitrary tails or changing latencies.

The [embedded processor fixture](../../crates/chassis-runtime/tests/support/linked_composition/live_latency.rs) owns a fixed `StereoMergePlan` inside a runtime activation. It forwards the plan’s completed tail rather than inferring it from latency and forwards stereo blocks and reset without using the renderer or replacement endpoints.

### Independent source tails

The [finite echo fixture](../../crates/chassis-runtime/examples/support/source_tails.rs) extends the independent-input example. Source A occupies `[1,6)` with one frame of latency and an echo seven frames after direct sound. B occupies `[3,10)` with three frames of latency and an echo two frames after direct sound. Two frames of compensation follow A. Both branches process through frame 9, with silence outside each input range.

For these **fixed** finite paths, add each aligned tail (including latency) to that branch's exclusive input end. Take the latest such end and subtract the common input end: `max(6 + 10, 10 + 5) − 10 = 6` drain frames. A has already processed four frames of silence. The global pass consumes 10 frames, drains 6 and trims the common 3-frame latency once, leaving 13 presentation frames. A's first echo coincides with B's direct sound at frame 8; A's last echo at frame 12 outlasts B. The calculation depends on known placement and unchanged tap settings. It is not a rule for subtracting elapsed time from arbitrary dynamic tail snapshots.

`cargo test --release --locked -p chassis-runtime --example aligned_inputs` checks the full mix, overlap and tail-only crops against hand-placed impulses and separately drained inserts. Three schedules include single-frame calls and a block spanning A's end. A five-frame drain limit yields `Cutoff` after 12 written frames; cancellation during drain yields `Cancelled` after 9. The caller declines both incomplete results. This offline example allocates output storage; only the original fixed-delay streaming path has a callback heap probe. Both examples ran and workspace checks passed (466 default, 490 all-feature tests, formatting, Clippy, rustdoc, cargo-deny and cargo-machete).

### Stateful preview checkpoints

The [checkpoint example](../../crates/chassis-dsp/examples/checkpoint_preview.rs) runs two independently placed mono sources through separate [EQ](equalization.md) and [compressor](dynamics.md) histories. The caller trims inserts at each clip end. While rendering, it clones both paths every 1,024 frames. A checkpoint at n contains the effects of frames strictly before n; n runs next. At a shared rate with fixed placement, each active source cursor is n minus its start. Other mappings may require explicit decoder or converter state.

For a nonempty preview, clone the latest valid checkpoint at or before its start, discard replayed frames up to the selection, then render the requested length. This leaves saved histories intact for out-of-order requests. With full coverage, replay costs at most 1,023 frames plus the requested output. Storage grows with checkpoint count and per-path state. A cold first render still processes the prefix.

An input edit at frame e invalidates checkpoints **after** e for these causal paths. The example invalidates the combined history even if only one path changed. Different settings, placements or upstream lookahead can require earlier invalidation. The caller owns this decision. Unlike [frame-local spectral edits](spectral.md#bounded-previews), these processors cannot generally recover exact history from a fixed amount of neighboring audio. Cloning these kernels is not a way to serialize or rewind arbitrary runtime or plug-in instances.

`cargo run --locked -p chassis-dsp --example checkpoint_preview` compares the mix with separately rendered clips and checks boundaries, overlapping releases, varied partitions and repeated out-of-order previews. Starting at 81,937 required 17 replay frames. Editing frame 81,919 made the 81,920 checkpoint stale. Replay from 80,896 (1,041 frames) and from zero both matched the edited crop exactly. The stale result differed. The release example test and workspace checks passed (455 default, 479 all-feature tests, formatting, Clippy, rustdoc, cargo-deny and cargo-machete).

### Alternate renders

Run `cargo run --locked -p chassis-dsp --example alternate_renders`. The [example](../../crates/chassis-dsp/examples/alternate_renders.rs) compares a [two-sample repair](repair.md) and a source exclusion through the same [linked compressor](dynamics.md) settings. It processes the identical prefix once and clones the detector **before** the first changed frame. Each branch owns its subsequent history. This works for this causal, clonable kernel with identical initial state and controls. Equal current input alone does not establish equivalent history. A processor with lookahead may already have seen the changed input.

The repair changes only left input samples 173 and 174. Sharing history through frame 172 reproduces both fresh renders, but starting the repaired branch cold does not. The unchanged right channel still differs at frame 175 because the original transient changed the shared gain. For a source excluded from frame zero, the valid shared prefix is empty. At frame 61 the isolated source is silent, yet subtracting its independently compressed output cannot undo gain reduction on the other channel. Subtraction succeeds for the linear half-gain control.

The application owns alternate inputs, summing and selection. No mixer or snapshot service is needed. Both branch orders and unequal block partitions match independent renders exactly in this fixture. Release example and workspace checks passed (465 default, 489 all-feature tests, formatting, Clippy, rustdoc, cargo-deny and cargo-machete).

## Verification

[Note routing tests](../../crates/chassis-runtime/tests/routing.rs) compare a reset held voice with a fresh activation. Reset clears the fixture’s infinite tail, preserves capacity rejection and ordered event delivery, and cannot recover a failed processor. Heap probes cover reset and subsequent use. Release routing and instrument tests passed, along with workspace tests (481 default, 500 all features), formatting, warning-denied Clippy and rustdoc, cargo-deny and cargo-machete.

Restart tests cover a later serial stage, a poisoned chain with an earlier completed request, embedded wet-to-outer forwarding, reset and live adoption. Release serial, merge and realtime tests passed in both feature configurations, including heap probes around queries. Workspace tests passed (480 default, 499 all features), as did formatting, warning-denied Clippy and rustdoc, cargo-deny and cargo-machete. The default runtime has no production dependencies.

The [serial fixture](../../crates/chassis-runtime/tests/support/linked_composition/chain.rs) primed two delay histories and a routed trim, reset in place and matched a fresh chain with the same completed controls under different partitions. Both matched hand-placed stereo impulses. Heap counters covered reset and processing. [Failure tests](../../crates/chassis-runtime/tests/serial_chain.rs) distinguish shape rejection, stage failure and a middle-stage reset panic. Release serial, routing and realtime tests passed, as did workspace tests (479 default, 498 all features), formatting, warning-denied Clippy and rustdoc, cargo-deny and cargo-machete.

Fixed merge execution, reset, rejection, failed activation, finite drain, embedded processing and stereo layout validation run by default. The default `cargo tree -p chassis-runtime --edges normal --locked` lists only the runtime. Release merge and realtime tests passed in both configurations, including live replacement and off-audio retirement with shared preparation. Workspace tests passed (477 default, 496 all features), as did formatting, warning-denied Clippy and rustdoc in both configurations, cargo-deny and cargo-machete.

[Parallel merge tests](../../crates/chassis-runtime/tests/parallel_merge.rs) verify completed control changes, reset, failed activation, queued and stale replacements, and heap-free timing reads across adoption. A one-frame impulse through a two-frame delay and a wet echo five frames later drained seven frames, yielding six presentation frames after trimming. Release composition and realtime tests passed. Workspace checks passed with 470 default and 496 all-feature tests, formatting, warning-denied Clippy and rustdoc, cargo-deny and cargo-machete.

[Compensation tests](../../crates/chassis-runtime/tests/compensation.rs) cover mixed frame and block calls, stereo isolation, wraparound, silent drain, reset, zero delay, mismatched lengths, timing overflow and heap activity. Release tests passed for compensation, serial timing, independent sources and merge failure/replacement with `shared-preparation`. Workspace checks passed with 470 default and 494 all-feature tests, formatting, warning-denied Clippy and rustdoc, cargo-deny and cargo-machete. This establishes storage and work bounds, not throughput or device qualification.

[Continuous mix automation](../../crates/chassis-runtime/examples/support/compressor_ramp.rs): the embedded compressor's 103-frame wet/dry trajectory matched a standalone sample reference under different offline and caller-scheduled partitions. Both covered an interior start and end, one-frame calls, a short final block and a transient while dry. Omitting the anchor at frame 20 altered audio under both schedules despite matching completed controls. Heap probes cover projection, admission and processing. The [device probe](../../tools/device-probe/src/lib.rs) uses the same projection in normalized coordinates after prefix padding. Release Rust probe tests passed, as did release render and compressor tests, offline edit tests and workspace checks (459 default, 483 all-feature tests, formatting, Clippy, rustdoc, cargo-deny and cargo-machete). No live device or format was qualified.

Fixed-plan reset: before the fix the embedded fixture emitted both queued impulses after an outer reset. The all-feature `realtime_alloc linked_composition` test now checks silence, fresh impulse timing and gain across short blocks, heap operations and destruction at deactivation. The all-feature `parallel_merge` suite covers zero latency, completed controls, revision and failed activation rejection. The aligned-input example test passed. Workspace tests passed 433 default and 449 all-feature; formatting, warning-denied Clippy and rustdoc, cargo-deny and cargo-machete passed.

Independent callers: `cargo run --locked -p chassis-runtime --example aligned_inputs` checked a hand-computed mix, control endpoints, length and preview crop. `cargo test --locked -p chassis-runtime --example aligned_inputs` also monitored streaming heap operations. The all-feature linked composition suite checked the outer impulse response across blocks and wet destruction at deactivation. The serial example passed; workspace tests passed 433 default and 447 all-feature. Formatting, warning-denied Clippy and rustdoc, cargo-deny and cargo-machete passed.

Sequential rendering: `cargo run --locked -p chassis-conformance-dsp --example offline_edit` matched samples and preset bytes across four partitions. The corresponding example tests retained the missing-anchor negative control. The runtime `render` and `routing` suites checked termination, valid counts, boundaries and note order. The linked composition tests below checked raw versus trimmed delay, a replayed preview against a full crop, routed final state and heap activity. Workspace tests passed 433 default and 446 all-feature. Formatting, warning-denied Clippy and rustdoc, cargo-deny and cargo-machete passed.

Prepared timing: `cargo test --locked -p chassis-runtime --test serial_chain --test routing` covered changing bounds, overflow, preflight and poisoning. The linked composition command below checked a nested two-delay impulse against the reported five samples and monitored heap operations during timing queries and processing. Workspace tests passed 427 default and 440 all-feature; formatting, warning-denied Clippy and rustdoc, cargo-deny and cargo-machete passed.


On 2026-12-17, macOS arm64 with Rust 1.100.1, formatting, warning-denied all-feature/all-target Clippy and warning-denied all-feature rustdoc passed. Workspace tests passed 424 default and 437 all-feature. The serial example and these test suites passed:

- `cargo test --locked -p chassis-runtime --test serial_chain`
- `cargo test --locked -p chassis-runtime --test routing`
- `cargo test --locked -p chassis-runtime --all-features --test parallel_merge`
- `cargo test --locked -p chassis-runtime --all-features --test realtime_alloc linked_composition`

These local checks cover correctness, allocation and bounded replacement. They are not release qualification, cross-format conformance, host support or throughput evidence.
