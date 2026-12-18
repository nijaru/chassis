# Serial composition

Status: pre-alpha. [`SerialChain`](../../crates/chassis-runtime/src/composition.rs) is an optional path for active stereo processors. It complements single-instance execution and does not own instances, documents, timelines or transport.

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

## Verification

On 2026-12-17, macOS arm64 with Rust 1.100.1:

- `cargo fmt --all -- --check`, warning-denied all-feature/all-target Clippy and warning-denied all-feature workspace rustdoc passed.
- `cargo test --workspace --locked` passed 414 tests; `cargo test --workspace --all-features --locked` passed 421.
- `cargo run --locked -p chassis-runtime --example serial_chain` passed.
- `cargo test --locked -p chassis-runtime --all-features --test realtime_alloc linked_composition` passed, including the heap-instrumented offline/callback chain and existing live latency tests.
- `cargo test --locked -p chassis-runtime --test serial_chain` passed its construction, validation-recovery and stage-poisoning checks.

These are local correctness and allocation checks, not a new release qualification, cross-format result, host claim or throughput measurement.
