# Composition

Status: pre-alpha. Optional stereo composition over ordinary runtime instances. It does not own documents, timelines, transport or scheduling.

## Serial chain

`SerialChain` borrows active stereo instances and runs them in order. By default every stage exposes one active main stereo input and output with no sidechain or other active ports; an explicit sidechain constructor permits one designated stereo sidechain stage. All stages must share a sample rate. Setup allocates two sample scratch buffers at the minimum stage maximum frame count.

`process` takes one context per stage, so callers route timed edits explicitly. It validates block shape and scheduling mode before running the first stage. Stages receive disjoint input and output slices in scratch; caller audio changes only after every stage succeeds. A successful callback performs no allocation or deallocation.

The chain never reactivates or resets instances; callers inspect `restart_requested` on the borrowed instances after dropping it. Latency is the sum of activation snapshots, with tails and clock translation left to the caller.

A chain-level shape error leaves histories unchanged and the chain usable. Once a stage runs, any admission or DSP error may follow earlier stage advancement, so the chain poisons itself and leaves caller audio unchanged. Drop it rather than retrying or assuming rollback. Panics propagate after the runtime marks that stage activation failed.

See [serial_chain.rs](../../crates/chassis-runtime/tests/serial_chain.rs), the runnable [serial_chain example](../../crates/chassis-runtime/examples/serial_chain.rs), and the [stereo chain fixture](../../crates/chassis-runtime/tests/support/linked_composition/chain.rs).

## Parallel stereo merge

With the `shared-preparation` feature, [composition::parallel](../../crates/chassis-runtime/src/composition/parallel.rs) supplies a replaceable dry/wet merge. A `StereoMergePlan` owns one active main stereo wet instance, fixed scratch and dry delay storage matching that activation's latency snapshot. Its input feeds both branches and its output sums processed wet with compensated dry audio.

A replacement may change latency or tail but must preserve the wet activation's complete `ProcessConfig` and stereo profile. `StereoMergePublisher` issues explicit revision tickets and queues at most one complete plan. Publication is bounded and reuses the [prepared-resource protocol](../../crates/chassis-runtime/src/prepared/shared.rs), including its ticket gate and `PreparedReturn` ownership. Incompatible, busy, closed or stale results stay on the control side with the complete plan still owned.

`StereoMergeAudio::connect` creates one submission slot and one return slot. On each `process` call it adopts at most one current plan before validating the block, then runs the live plan. A stale queued plan returns unadopted. Adoption swaps both branches and compensation together and is not rolled back if the block fails. The callback moves plan storage into the return slot without destroying it; move the audio endpoint off callback before drop so live storage and any retained return are reclaimed there.

Replacement resets wet history and dry compensation. Callers may initialize a fresh wet instance's durable parameters before activation. This is not a seamless graph edit or history transfer.

Block-shape rejection or wet failure leaves caller audio unchanged and does not advance dry compensation. Wet failure can end the activation, leaving further calls failed until replacement. Dropping the audio endpoint closes publication.

## Control, note and sidechain routes

`ParameterRoutes` maps source `ParameterIndex` streams to explicit target stages and parameters. `SerialChain::with_routes` validates stage and target parameter indices at setup and allocates bounded per-stage event scratch. `process_routed` preserves source offsets and order, supports explicit fan-out, rejects duplicate or ambiguous routes, and rejects unrouted events or exhausted stage capacity before any stage runs. Manual per-stage contexts remain available.

`RoutedInstance` borrows one active runtime and maps explicit source note ports (including a `None` wildcard route) to a validated `Notes` input port. It preserves offsets, source order and note identity in fixed scratch. `process` and `process_with_output` reject unrouted or over-capacity notes before runtime processing. MIDI streams remain on the runtime's native process context.

`SerialChain::with_sidechain` and `SerialChain::with_routes(..., Some(stage))` route one caller stereo sidechain input to one stage with an active stereo sidechain port. Other stages stay main-only. Missing, unexpected, out-of-range or wrong-length sidechain input is rejected before processing. Only native note ports are routed by `RoutedInstance`; MIDI remains on the runtime native process context.

## Verification

On 2026-12-17, macOS arm64 with Rust 1.100.1, formatting, warning-denied all-feature/all-target Clippy and warning-denied all-feature rustdoc passed. Workspace tests passed 424 default and 437 all-feature. The serial example and these test suites passed:

- `cargo test --locked -p chassis-runtime --test serial_chain`
- `cargo test --locked -p chassis-runtime --test routing`
- `cargo test --locked -p chassis-runtime --all-features --test parallel_merge`
- `cargo test --locked -p chassis-runtime --all-features --test realtime_alloc linked_composition`

These local checks cover correctness, allocation and bounded replacement. They are not release qualification, cross-format conformance, host support or throughput evidence.
