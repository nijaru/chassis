# Current task — reset an embedded prepared merge

Close the [composition milestone](roadmap.md#active-milestone--composition-and-rendering) lifecycle gap found by the [independent callers](design/composition.md#independent-callers). An outer processor owns a fixed `StereoMergePlan` and processes real blocks, but cannot reset its wet processor or dry compensation in place. A no-op reset retains old samples. Building a replacement is not a callback-safe substitute.

## Reproduce first

Read [runtime reset and failure semantics](design/runtime.md) and the [parallel merge contract](design/composition.md#parallel-stereo-merge). Extend `embedded_plan_reports_and_processes_through_an_outer_activation` in `crates/chassis-runtime/tests/support/linked_composition/live_latency.rs`. Queue an impulse, reset the outer activation before the impulse emerges, then feed silence. Demonstrate the stale output before implementing the fix.

## Implement and verify

- Provide bounded in-place reset for the fixed plan. Forward the wet runtime reset and clear both dry histories and the delay cursor. Preserve consumed controls, revision, activation latency and storage. Specify failure behavior; reset must not revive a failed activation.
- Forward the outer reset and check both channels across short blocks, a fresh impulse, non-default gain, zero latency, and no allocation, destruction or publication during reset. Keep replacement and retirement semantics unchanged. Do not generalize to resetting a live graph.
- Run `cargo test --locked -p chassis-runtime --all-features --test realtime_alloc linked_composition`, the `parallel_merge` suite, `cargo test --locked -p chassis-runtime --example aligned_inputs` and workspace checks.

**Stop** when the embedded processor passes reset and deactivation checks. Record the contract and evidence in [composition](design/composition.md), then review the milestone exit and choose the next task from a demonstrated workload.
