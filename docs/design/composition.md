# Serial composition

Status: pre-alpha. [`SerialChain`](../../crates/chassis-runtime/src/composition.rs) and the feature-gated [parallel stereo merge](#parallel-stereo-merge) are optional paths for active stereo processors. They complement single-instance execution and do not own documents, timelines or transport.

## Contract

- The caller activates ordinary [`InstanceRuntime`](../architecture.md#ownership) instances and lends them for the chain's lifetime. Dropping the chain releases the borrows so the caller can inspect, edit, reactivate or deactivate each instance. Two uses of one component remain distinct instances with separate parameter state, control state and DSP history.
- Every stage must be active and expose exactly one active main stereo input and one active main stereo output, with no other active audio ports and no sidechain. All stages must use the same sample rate. A stage that requires an unavailable sidechain cannot be activated into this route.
- Setup allocates two scratch buffers, each holding two channels at the minimum active maximum frame count across stages. Processing never resizes or reallocates them. The chain does not allocate a per-block intermediate buffer or retain temporary sample borrows.
- `process` takes a frame count, one [`ProcessContext`] per stage, and the caller's two channel buffers. The contexts must describe that frame count and the same scheduling mode. Each context is passed only to its corresponding stage, so the caller controls routing of timed edits; the chain does not merge or reinterpret event streams. Frame-count, context-count, mode and audio-length checks run before the first stage.
- Each stage receives disjoint input and output slices in the prepared buffers. Caller samples are not rewritten until every stage succeeds. Caller input is copied into scratch at block admission and the last stage's output is copied back on success. Work is bounded by the frame count, stage count and each activation's existing validation bounds. A successful callback performs no heap allocation or deallocation; this is checked under heap instrumentation in the existing linked-composition test.
- Serial latency is the sum of the stages' activation-latency snapshots. This path does not add delay compensation; a parallel merge owns that concern. Tails and clock/time translation remain with the caller.
- A chain never activates, replaces, resets or deactivates stages. If a stage reports `restart_requested`, the caller drops the chain and performs its normal off-audio reactivation workflow. An active chain cannot be mutated behind its borrow.

## Failure and recovery

Chain-level rejection before stage execution leaves processing histories unchanged and the chain usable. That covers an exceeded frame capacity, wrong context count, context frame-count mismatch, scheduling-mode mismatch, or caller channel length mismatch.

Once stage execution begins, a runtime admission failure or DSP failure may occur after earlier stages have advanced. The chain therefore poisons itself, leaves the caller's sample buffers unchanged, and returns the stage index with its [`InstanceProcessError`]. Do not retry that chain or assume rollback. Drop it, inspect or discard the affected instances as appropriate, and create processing histories again for another attempt. A panic propagates after the runtime marks that stage's activation failed; the chain is likewise unusable and should be dropped.

The caller-facing validation and failure cases are covered in [`serial_chain.rs`](../../crates/chassis-runtime/tests/serial_chain.rs). The runnable [`serial_chain` example](../../crates/chassis-runtime/examples/serial_chain.rs) demonstrates the same heterogeneous stage description with fresh instances in offline and callback block schedules.

## Parallel stereo merge

With the `shared-preparation` feature, [`composition::parallel`](../../crates/chassis-runtime/src/composition/parallel.rs) supplies a prepared dry/wet merge. It is optional and does not replace serial chains or single-instance processing.

- A [`StereoMergePlan`](../../crates/chassis-runtime/src/composition/parallel.rs) owns one active main stereo wet instance, fixed processing scratch and dry-branch delay storage sized to that activation's latency snapshot. Zero latency is accepted. The wet activation and dry delay must remain a matched pair; replacing one replaces the whole plan.
- The plan's sample input feeds both branches: wet processing reads the input into scratch, while the dry branch is delayed by the wet activation latency. On success the plan sums wet output and compensated dry input into the caller buffers. The plan exposes its explicit revision and latency.
- A replacement may change latency and tail, but must preserve the wet activation's complete `ProcessConfig` and stereo routing profile. `StereoMergePublisher::try_publish` validates this and the ticket revision before enqueueing. Incompatible, closed or stale results return the untouched complete plan to the control side. A plan whose wet preparation or activation fails never reaches publication.
- `StereoMergeAudio::connect` creates one bounded submission slot and one bounded return slot. Control issues an explicit revision ticket, prepares a fresh complete plan off callback, and keeps at most one submission outstanding until collecting its return. Audio adopts at most one whole current plan per `process` call before validating or running that block. Adoption is not rolled back if the wet branch later rejects or fails the block. A stale queued plan is returned unadopted; a current adoption atomically swaps both branches and compensation, returning the displaced plan.
- Replacement histories reset. A new plan owns a fresh wet activation and an empty dry delay; no history, parameter gesture, or state transfers implicitly. Callers may initialize the fresh wet instance's durable parameters before activation when that matches their intended replacement semantics. This is not a seamless graph edit or concurrent history reconciliation.
- Audio hands displaced or stale plans to the control side through the return slot and never destroys their last owner. The callback allocates and deallocates no plan storage. Move the audio endpoint off callback before drop for teardown so its live plan and both bounded queues are reclaimed there.
- Block-shape rejection or wet processing failure leaves caller buffers unchanged and does not advance dry compensation, because dry processing starts only after wet processing succeeds. Wet admission or DSP failure can end the wet activation; further calls fail until the plan is replaced. Dropping the audio endpoint closes publication. A failed block does not restore an already adopted plan.

Callback work includes bounded copying, one wet pass, one dry delay pass, mixing, and at most one queue pop/push. The [live latency fixture](../../crates/chassis-runtime/tests/support/linked_composition/live_latency.rs) exercises aligned timed dry/wet output, unequal-latency replacement, stale worker rejection, two consecutive blocks after a switch, heap instrumentation and off-audio destruction. [Parallel merge tests](../../crates/chassis-runtime/tests/parallel_merge.rs) cover offline and callback schedules with impulses and short final blocks, incompatible and busy publication, superseded audio handoff, stale tickets, stereo rejection and dry-position preservation.

## Verification

On 2026-12-17, macOS arm64 with Rust 1.100.1:

- `cargo fmt --all -- --check`, warning-denied all-feature/all-target Clippy and warning-denied all-feature workspace rustdoc passed.
- `cargo test --workspace --locked` passed 414 tests; `cargo test --workspace --all-features --locked` passed 426.
- `cargo run --locked -p chassis-runtime --example serial_chain` passed.
- `cargo test --locked -p chassis-runtime --all-features --test realtime_alloc linked_composition` passed all four tests, including heap-instrumented serial processing, live merge alignment, stale replacement and off-audio destruction.
- `cargo test --locked -p chassis-runtime --all-features --test parallel_merge` passed its publication, rejection, compensation-position and offline/callback impulse checks.
- `cargo test --locked -p chassis-runtime --test serial_chain` passed its construction, validation-recovery and stage-poisoning checks.

These are local correctness and allocation checks, not a new release qualification, cross-format result, host claim or throughput measurement.
