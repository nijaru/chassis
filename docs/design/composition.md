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

## Caller-owned mixed path

The [mixed path example](../../crates/chassis-runtime/examples/mixed_path.rs) runs a standalone linked compressor before the [walkthrough gain](../../examples/stereo-gain/gain.rs). The caller owns both histories and one 64-frame planar stereo scratch buffer (1,024 sample bytes). Compression writes directly into scratch; gain can run in place there. The manual serial fixture splits at threshold edits. The routed variant keeps whole blocks intact. Both stages have zero latency and produce no tail on silent input, even while the detector releases.

Unlike `SerialChain`, this path needs no stage list, per-stage context array or second stereo buffer. In return the caller checks the block, orders reset, tracks failure and commits audio. The caller can retry after a shape error, a rejected routed edit or an invalid threshold encountered while processing a detector copy. The path commits that copy immediately before invoking the managed stage. From then on, even an admission error from a manually supplied gain context invalidates the path. Stop processing, deactivate and drop off the audio thread, then prepare fresh processors and replay from a known starting point. Reset is for a healthy path and preserves completed settings.

Keep this as [example code](validation.md#mixed-stereo-path). These fixed orderings do not justify widening the sealed stage interface. The common work is protecting output and managing failure across stages, not giving every kernel a component lifecycle.

### Delayed dry/wet mix

The [delayed variant](../../crates/chassis-runtime/examples/support/delayed_mix.rs) follows the compressor with the managed delay instead of gain. The path prepares a dry compensation ring from the reported wet latency. The delay uses one [standalone delay line](delay.md#tap-order) per channel, including space for an optional echo. Both rings are prepared and retired off audio. The same wet scratch serves both examples. Once wet processing succeeds, advance dry once per source frame, average the aligned samples into scratch and commit. A healthy reset clears both rings and the detector.

As in [parallel stereo merge](#parallel-stereo-merge), the drain bound is the larger of the completed wet tail and the compensated dry tail. The delay already counts latency. Keep edits on the input timeline and feed silence through both branches to drain. The [trial](validation.md#delayed-mixed-path) uses a fixed 50/50 mix; the SDK merge sums its branches. Reuse `StereoCompensation` for ring ownership and timing. Keep the mix law and failure policy local: here a rejected wet event can follow compressor advancement, unlike rejection before a single wet instance runs.

### Ordered mixed steps

The [step example](../../crates/chassis-runtime/examples/support/mixed_steps.rs) routes up to 12 points per block of at most 64 frames. The caller selects a half-open interval from a sorted source. The router checks capacity, order and membership, then subtracts the block start once. It appends threshold and gain steps to separate fixed arrays in source order. For accepted edits at the same frame, the last value for each destination wins. An invalid edit rejects the block even if a later edit would replace it. There is no inter-stage event feedback.

The gain index is resolved at setup. Its descriptor checks plain values before processing. A scalar compressor clone applies every threshold step before its frame, writing only scratch. Invalid thresholds discard the candidate even after earlier frames were computed. Once the path commits the detector, a managed failure still ends the path. This relies on a cheap, allocation-free compressor clone, not a requirement to clone arbitrary processors.

Like [managed routing](#control-note-and-sidechain-routes), this preserves offsets and bounds event work before invoking the managed stage. Unlike managed routing, the caller owns a typed destination choice and applies numerical steps directly. The router scans the block's points once and the compressor traverses frames and threshold steps once. The managed instance receives one ordinary event slice. [Evidence](validation.md#ordered-mixed-steps) covers steps, not ramp projection or arbitrary fan-out.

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

`RoutedInstance` borrows one active runtime and maps explicit source note ports (including a `None` wildcard route) to a validated `Notes` input port. It uses [`NoteEvent::with_port`](events-transport.md#semantic-note-events) to preserve offsets, source order and note identity in fixed scratch. Both [processing methods](../../crates/chassis-runtime/src/composition/routing.rs) now take a `ProcessContext` in place of separate mode, transport and note arguments. For a note-only caller, use `ProcessContext::with_note_events(mode, transport, ParameterEvents::empty_for_block(frames), notes)`. For an automated instrument, supply destination-local controls instead:

```rust,ignore
let context = ProcessContext::with_note_events(mode, transport, controls, notes);
route.process_with_output(frames, context, buffers, sink)?;
```

Use `with_events` for destination-local MIDI as well. Only note ports are translated. Each note keeps its index and offset, so an explicit `with_input_order` still names the same events. Independent families acquire no order. Withheld parameters remain hidden from DSP but subject to admission. The route rejects mismatched note frames, unmapped addresses and insufficient note scratch before calling the runtime. The runtime checks the other streams and activation bounds before DSP. [Direct and routed delivery](validation.md#automation-alongside-routed-notes) share the same retry and terminal failure rules.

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

Keep manual contexts for callers with their own scheduler. Prepared routing translates addresses and checks capacity; it does not choose edits. Share block validation, stage execution and failure handling between manual and routed delivery. Do not add a method for each combination of streams. Pass simultaneous notes and automation in one context. A second process call would advance the same history twice.

Use `RenderBlock::offset` for points and `RenderBlock::ramp` for inclusive plain or normalized segments. The latter delegates to `Ramp::project(source_start, offsets, segment, value)`. An independently scheduled caller passes a half-open range of valid offsets inside its block. The first offset maps to `source_start`; padding outside that range receives no points. For example, a source starting at frame 12 in offsets `5..8` maps frames 12–14 to offsets 5–7. Empty intersections emit nothing. A single covered sample emits one set; a longer intersection adds one linear endpoint. Projection uses constant storage and at most two source evaluations. Callers bound the evaluator, reserve event space and merge multiple segments in order.

For plain float sets on one parameter, prepare [`FloatSteps`](../../crates/chassis-runtime/src/render.rs) once from a borrowed slice or an owned vector of `(absolute_frame, value)` pairs. Preparation checks nondecreasing positions in linear time. Release owned storage off audio. Pass `block.input.clone()` or an independent half-open input range to `steps.project(input, index, &mut scratch)`. Use the returned prefix for event admission. The caller still resolves the index, validates values and respects the processor’s event budget.

Empty input emits nothing. Otherwise two binary searches locate the window. Projection writes one set per point in source order, including ties. A range longer than `u32::MAX` frames or insufficient storage fails before any write. Capacity failure reports the required count without walking the rejected points. No cursor advances: a caller can resize off audio or split the window and retry. Splitting cannot separate simultaneous points. This guarantee ends at projection; it does not rewind readers or processors.

A point on the next block boundary belongs to that next block. For a crossing ramp, evaluate the original segment at the first and last covered samples in its interpolation domain, not just at events inside the block. Follow the [parameter contract](parameters-state.md) for anchors, one-sample blocks and event capacity. Preserve coincident event order. The caller supplies source history and transport; slicing a block does not imply a seek or a new musical clock.

Reuse ordinary processing for input and silent drain. Report consumed input, presentation position and valid output frames separately, including on cancellation or cutoff. Buffer capacity and padding are not rendered duration. With the same history, source mapping, processing settings and events, a preview must match the corresponding crop of a latency-compensated full render. Trimming discards initial delayed frames from presentation; it does not shift input automation or add latency to the tail. No driver may infer rollback from unchanged output after a stage failure.

### Authored linear ramps

Use [`Ramp::linear`](../../crates/chassis-runtime/src/render.rs) for a straight line between two authored points. For example:

```rust
let rise = Ramp::Plain(mix).linear((100, 0.), (164, 1.)).unwrap();
let points = rise.in_block(block);
let events = ParameterEvents::new(points.as_slice(), block.frames, limit)?;
```

Positions must strictly increase. Use a set for an instantaneous change. Non-finite values and normalized coordinates outside 0..=1 return `None` at construction. Plain values still require parameter-specific admission. The source stores the resolved parameter index; use it with the schema that supplied that index.

`rise.value_at(132)` gives `Some(0.5)`. Both endpoint values are returned unchanged. Outside the inclusive segment the result is `None`; the caller chooses any hold policy. For a separate scheduler, `rise.project(132, 3..10)` emits the source values at 132 and 138 at offsets 3 and 9. Both projection methods use the same [inline result](#projected-ramp-events) and clipping rules as a custom evaluator.

Evaluation subtracts integer positions before converting distances to f64. It interpolates from the nearer endpoint using the parameter cursor’s arithmetic, avoiding an overflowing difference for opposite signs. Integer distances above 2⁵³ can round. Fractional values can differ from a source rounded only after exact rational evaluation. Clipped endpoints also undergo block-local interpolation, so arbitrary partitions need not yield bit-identical interiors. Keep a custom evaluator when the source defines its own rounding. See [authored ramp checks](validation.md#authored-linear-ramps).

### Projected ramp events

[`Ramp::project` and `RenderBlock::ramp`](../../crates/chassis-runtime/src/render.rs) return a `ProjectedRamp` containing zero, one or two events inline. Evaluation finishes before return. The result borrows neither the source evaluator nor the block. Keep it alive while borrowing its slice:

```rust
let points = block.ramp(segment, Ramp::Plain(index), value);
let events = ParameterEvents::new(points.as_slice(), block.frames, limit)?;
```

Projection does not check the parameter schema or the caller’s event budget. A single ramp needs no collection buffer. For multiple streams, iterate by value and merge in offset order before admission. `as_slice()` and `len()` describe only the remaining events. Consuming an anchor leaves just the endpoint; a linear endpoint alone need not reproduce the original ramp. Neither borrowing nor iteration evaluates the source again. See the [projection checks](validation.md#projected-ramp-events).

### Float step capacity

At setup, use `steps.max_events(max_frames)` to find the largest number of slots that [projection](#block-delivery) can require for **one parameter** in any block of up to that width. The block can start anywhere. Tied sets count separately. Zero width and empty timelines return zero. No representable half-open input range includes a point at `usize::MAX`, so it never counts.

The query makes a linear pass over the ordered points using constant extra space. For each possible last point it drops earlier points whose distance is at least the block width. Each point enters and leaves the window at most once. No scan over empty frames or per-block query is necessary.

The [embedded compressor](../../crates/chassis-runtime/examples/embedded_compressor.rs) checks three scratch slots and a four-event activation limit before processing. Its four mix edits cannot all land in one 64-frame block. A combined budget must also cover other streams admitted against that limit. Summing per-parameter maxima is conservative when their busiest blocks differ. The query does not validate values, coalesce sets or change admission rules. See [capacity checks](validation.md#float-step-capacity).

## Independent callers

For mixed-rate sources, the caller maps [clip boundaries and edits](media-execution.md#mixed-rate-clip-boundaries), supplies converted PCM and accounts for converter delay once before applying processor timing. The runtime does not change sample rates.

The [aligned inputs example](../../crates/chassis-runtime/examples/aligned_inputs.rs) places two PCM sources on a common frame clock. A one-frame processor followed by two frames of compensation aligns with a three-frame processor. Gain changes apply before delay. A separate [streaming test](../../crates/chassis-runtime/examples/support/aligned_stream.rs) compares pure delays under `RenderPlan` and one-, three- and four-frame streaming calls, including calls crossing the source end. It skips leading latency before feeding [aligned blocks](measurement.md#blockwise-comparison) to the meter and checks each against the offline reference. Only the caller knows placement, summing and the preview selection. This proves fixed-delay alignment, not a policy for arbitrary tails or changing latencies.

The [embedded processor fixture](../../crates/chassis-runtime/tests/support/linked_composition/live_latency.rs) owns a fixed `StereoMergePlan` inside a runtime activation. It forwards the plan’s completed tail rather than inferring it from latency and forwards stereo blocks and reset without using the renderer or replacement endpoints.

### Independent source tails

The [finite echo fixture](../../crates/chassis-runtime/examples/support/source_tails.rs) extends the independent-input example. Source A occupies `[1,6)` with one frame of latency and an echo seven frames after direct sound. B occupies `[3,10)` with three frames of latency and an echo two frames after direct sound. Two frames of compensation follow A. Both branches process through frame 9, with silence outside each input range.

For these **fixed** finite paths, add each aligned tail (including latency) to that branch's exclusive input end. Take the latest such end and subtract the common input end: `max(6 + 10, 10 + 5) − 10 = 6` drain frames. A has already processed four frames of silence. The global pass consumes 10 frames, drains 6 and trims the common 3-frame latency once, leaving 13 presentation frames. A's first echo coincides with B's direct sound at frame 8; A's last echo at frame 12 outlasts B. The calculation depends on known placement and unchanged tap settings. It is not a rule for subtracting elapsed time from arbitrary dynamic tail snapshots.

`cargo test --release --locked -p chassis-runtime --example aligned_inputs` checks the full mix, overlap and tail-only crops against hand-placed impulses and separately drained inserts. The [metered export checks](validation.md#metered-stereo-export) also cover empty selections, cancellation, cutoff and output failures.

### Metered stereo export

Run `cargo run --locked -p chassis-runtime --example aligned_inputs` for the [caller walkthrough](../../crates/chassis-runtime/examples/aligned_inputs.rs). It exports the 13-frame mix to memory with a linked compressor and gain steps on A. It captures the detector before input 4, reuses both readers and verifies presentation frames [11,13) against the export. The [regression suite](validation.md#offline-export-walkthrough) runs separately.

The [offline export](../../crates/chassis-runtime/examples/support/source_tails.rs) borrows two sequential readers at their clip origins. Both clips have declared lengths on the same frame clock. For each reader, intersect its placed interval with `block.input`, read exactly that many interleaved little-endian f64 stereo frames and place them at the overlap's offset in a zeroed planar block. Empty intersections, including drain, consume no bytes. A short read can split a sample; premature EOF is an error, not silence. Both inputs are read before processing either path. An error may already have advanced both readers, so retry from fresh readers and processors, not from the failed block.

The caller selects frames in presentation coordinates. Pair `block.output` with the valid scratch indices `block.skip..block.frames`. Sum both channels once per selected frame and use those same values for the per-channel meters and interleaved little-endian f64 bytes. Trimming, silence used to drain the effects and padding used to finish the [inter-sample estimate](measurement.md#inter-sample-peak-estimate) have different meanings. Meter only selected output, including selected tails. Finish the estimator once at the selection boundary, so readings describe the exported signal with zero edges, not its surrounding context.

`RenderReport::written` counts the full presentation prefix, not the selected frames or accepted bytes. In project mode, only publish readings after `Complete` and a successful sink flush. A write failure may leave part of a frame; a flush failure may leave every byte. The caller owns staging, disposal and retry. A successful flush alone does not imply atomic replacement or durable storage.

Keep this offline policy local. The driver already supplies valid spans, latency trim and completion status; the caller chooses the crop, encoding and destination. The [bounded reader and writer checks](validation.md#streamed-placed-sources) do not make arbitrary I/O safe for a realtime callback. Project mode filters the output only: the entire input and finite drain still run.

### Staged file export

The [file-backed test](../../crates/chassis-runtime/examples/support/staged_export.rs) assumes one writer in a caller-owned directory. Create a sibling file exclusively. If the name is taken, leave it alone. Render into the staging file, flush and close it, then rename it over the destination. Only after rename succeeds does the caller replace its in-memory readings and checkpoint with the candidate summary.

Distinguish creation, rendering (including write and flush failures) and publication errors. On failure after creation, remove only the staging file this attempt created. Report a cleanup error alongside the original failure. Retry with fresh readers, processors and destination storage.

The [replacement checks](validation.md#staged-file-export) concern ordinary error returns on a local filesystem. The file and in-memory summary do not form a crash-safe transaction. No filesystem sync, concurrent writer coordination, cross-filesystem move or realtime file I/O is implied.

### Bounded presentation selections

For the same two fixed echo paths, a separate caller request exports exactly [start, end). Reject reversed ranges and ends beyond the known presentation length before reading. A valid empty selection processes nothing and still requires a successful flush. Otherwise sequential readers replay from zero to preserve history. With common latency L and input length N, stop after end + L steps: consume min(N, end + L) input frames, then drain max(0, end + L − N) silent frames. Bound the driver’s source interval and drain limit, not the reader’s preferred chunk size. Clip ends used to compute the remaining echo bound cannot extend past the input actually supplied.

An intentional stop can yield `RenderStatus::Cutoff`. Accept it only for selection mode when consumed input, silent drain and selected frame count all match the request. Reject cancellation, processing errors and I/O failures. Flush before returning a selection result, which reports input and drain counts without claiming project completion. The same drain limit in project mode can be an incomplete export.

The [range checks](validation.md#bounded-presentation-selections) reuse the driver's partition clipping, trim and output spans. Only the fixed-path horizon and the decision to stop early belong to this caller. No second scheduling loop or public driver change was necessary. This does not establish a history bound for arbitrary processors.

### Finite echo preroll

After the common latency trim, the [fixed echo mix](../../crates/chassis-runtime/examples/support/source_tails.rs) at presentation frame t depends on A at t and t−7, and B at t and t−2. These are the inputs after applying each source’s gain at the corresponding input frame. For a nonempty selection starting at s, fresh processors can start at origin = max(0, s−7). Compensation aligns the direct paths, so the common latency affects the stop and trim, not the seven-frame history. This bound comes from the taps, not the reported tail.

Position each raw PCM reader at the number of its clip frames strictly before origin, capped at the clip length, times 16 bytes. Use absolute input positions in `RenderPlan::source`. Add origin to the driver's pass-relative output positions before filtering the selection. Consumed counts are now relative to origin. The same driver, silent drain, metering and publication rules apply. Invalid selections move neither cursor. If a seek or read fails, either cursor may have advanced; reposition both on a fresh attempt.

The [comparison](validation.md#finite-echo-preroll) needed no second rendering loop. Keep the proof of history and byte mapping with the caller. Arbitrary processors may need origin replay or a valid checkpoint; an earlier control edit can persist even after its audio has left a delay line.

### Held gain on seek

The two pre-delay gains start at unity. Each has its own ordered list of plain sets on the absolute input clock. Before rendering, reject decreasing positions and values outside [0,1], including nonfinite values. Keep the last set at each frame after validating every edit. This is specific to plain sets on one gain; intermediate values at the same frame have no effect on a sample.

At setup, use `FloatSteps::before(origin)` to find the last earlier set. Apply that value to the fresh instance if present. Leave edits at the origin for offset zero of the first nonempty input block. Project each path against the same absolute input range. Empty calls and drain emit no sets. The runtime holds the last completed value across blocks.

The prepared lists use storage proportional to the supplied edits. Each path has eight event slots for eight frames, with at most one effective set per frame. The [seek checks](validation.md#held-gain-on-seek) use existing runtime setters and block offsets. Keep coalescing and restoration local: the [mixed step router](#ordered-mixed-steps) preserves separate destinations and cannot assume all simultaneous edits are interchangeable.

### Compressor before automated echoes

The [stateful selection walkthrough](../../crates/chassis-runtime/examples/aligned_inputs.rs) adds a standalone linked stereo compressor before A’s gain. The seven-frame echo window bounds how far back the **compressor output** is needed, not how much raw input determines that output. A transient on the left can still attenuate the right after it has left the delay.

A checkpoint at c holds a compressor clone after processing [0,c). For a nonempty selection starting at s, use the saved state only if c ≤ max(0, s−7) and the prefix is still valid. Otherwise start with a fresh compressor at zero. Position both readers and restore both gains at the chosen origin. Rebuild delays and compensation from empty; discard their output up to s. Only input frames advance the compressor. It produces no tail of its own.

An edit to A before c invalidates this checkpoint. An edit at c runs next and needs no invalidation. This rule assumes fixed placement, sample rate and compressor settings. The checkpoint contains no downstream gains, delay lines or meter state. The [original comparison](validation.md#compressor-before-automated-echoes) used a separate pass over A. The current example captures state during export without managed processor snapshots or a shared cache.

### Checkpoint capture during export

A full project render can request one absolute input boundary from zero through the input end. Reject a later boundary before reading. The [insert](../../crates/chassis-runtime/examples/support/source_tails.rs) advances its linked detector through the frames strictly before the requested boundary, clones the state and next frame number once, then processes the rest of the block. This splits only the compressor loop. Gains, delays, compensation and output still see the original blocks. Zero calls and silent drain never advance the detector.

The candidate stays local until the driver completes and the destination flushes. Only a successful summary can replace a previously saved checkpoint. An incomplete render, read error, processing failure or destination error leaves the old checkpoint alone, even when the requested input frame has passed. This is an application publication rule, not a guarantee that output bytes can be rolled back.

The [capture checks](validation.md#checkpoint-capture-during-export) keep the independent prefix pass in tests only. One requested checkpoint avoids repeating work when the project is already being rendered; it does not accelerate a first seek without a usable checkpoint.

### Stateful preview checkpoints

The [checkpoint example](../../crates/chassis-dsp/examples/checkpoint_preview.rs) runs two independently placed mono sources through separate [EQ](equalization.md) and [compressor](dynamics.md) histories. The caller trims inserts at each clip end. While rendering, it clones both paths every 1,024 frames. A checkpoint at n contains the effects of frames strictly before n; n runs next. At a shared rate with fixed placement, each active source cursor is n minus its start. Other mappings may require explicit decoder or converter state.

For a nonempty preview, clone the latest valid checkpoint at or before its start, discard replayed frames up to the selection, then render the requested length. This leaves saved histories intact for out-of-order requests. With full coverage, replay costs at most 1,023 frames plus the requested output. Storage grows with checkpoint count and per-path state. A cold first render still processes the prefix.

An input edit at frame e invalidates checkpoints **after** e for these causal paths. The example invalidates the combined history even if only one path changed. Different settings, placements or upstream lookahead can require earlier invalidation. The caller owns this decision. Unlike [frame-local spectral edits](spectral.md#bounded-previews), these processors cannot generally recover exact history from a fixed amount of neighboring audio. Cloning these kernels is not a way to serialize or rewind arbitrary runtime or plug-in instances.

`cargo run --locked -p chassis-dsp --example checkpoint_preview` compares the mix with separately rendered clips and checks boundaries, overlapping releases, varied partitions and repeated out-of-order previews. Starting at 81,937 required 17 replay frames. Editing frame 81,919 made the 81,920 checkpoint stale. Replay from 80,896 (1,041 frames) and from zero both matched the edited crop exactly. The stale result differed.

### Alternate renders

Run `cargo run --locked -p chassis-dsp --example alternate_renders`. The [example](../../crates/chassis-dsp/examples/alternate_renders.rs) compares a [two-sample repair](repair.md) and a source exclusion through the same [linked compressor](dynamics.md) settings. It processes the identical prefix once and clones the detector **before** the first changed frame. Each branch owns its subsequent history. This works for this causal, clonable kernel with identical initial state and controls. Equal current input alone does not establish equivalent history. A processor with lookahead may already have seen the changed input.

The repair changes only left input samples 173 and 174. Sharing history through frame 172 reproduces both fresh renders, but starting the repaired branch cold does not. The unchanged right channel still differs at frame 175 because the original transient changed the shared gain. For a source excluded from frame zero, the valid shared prefix is empty. At frame 61 the isolated source is silent, yet subtracting its independently compressed output cannot undo gain reduction on the other channel. Subtraction succeeds for the linear half-gain control.

The application owns alternate inputs, summing and selection. No mixer or snapshot service is needed. Both branch orders and unequal block partitions match independent renders exactly in this fixture.

## Verification

| Contract | Evidence |
| --- | --- |
| Serial timing, reset and failure | [Serial tests](../../crates/chassis-runtime/tests/serial_chain.rs) distinguish shape rejection, stage failure and a middle-stage reset panic. The [linked fixture](../../crates/chassis-runtime/tests/support/linked_composition/chain.rs) checks a five-frame cascaded delay and compares reused routes and histories after reset with a fresh chain at matching controls. |
| Routing | [Routing tests](../../crates/chassis-runtime/tests/routing.rs) cover explicit control and sidechain destinations, note identity and order, capacity rejection, held-voice reset and failure. |
| Compensation and merge | [Compensation](../../crates/chassis-runtime/tests/compensation.rs) covers wraparound, zero delay, mismatched lengths and overflow. [Merge tests](../../crates/chassis-runtime/tests/parallel_merge.rs) check dry history on rejection, completed controls, reset and drain: two frames of delay plus a five-frame echo require seven drain frames, not nine. |
| Embedding and replacement | The [outer processor](../../crates/chassis-runtime/tests/support/linked_composition/live_latency.rs) checks impulse timing, silence after reset and restart forwarding. Shared preparation adds live replacement, stale returns and off-audio retirement. The default runtime has no production dependencies. |
| Block boundaries | [Continuous automation](../../crates/chassis-runtime/examples/support/compressor_ramp.rs) matches a sample reference across schedules. Omitting the anchor at frame 20 changes audio despite matching completed controls. The [device probe](../../tools/device-probe/src/lib.rs) also projects ramps after prefix padding. [Offline editing](../../examples/clap-conformance/dsp/examples/offline_edit.rs) checks samples and preset bytes across partitions. |

Run both feature configurations to distinguish fixed execution from publication:

```sh
cargo test --release --locked -p chassis-runtime --test serial_chain --test routing --test parallel_merge --test render --test realtime_alloc --example aligned_inputs --example embedded_compressor
cargo test --release --locked -p chassis-runtime --all-features --test parallel_merge --test realtime_alloc
```

Heap probes cover the exercised callback paths. These checks do not establish throughput, format conformance or device and host support. See [qualification evidence](validation.md) for those boundaries.
