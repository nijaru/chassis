# Current task — reusable serial processing

Implement [step 1 of composition and rendering](roadmap.md#active-milestone--composition-and-rendering). A caller should choose a serial chain at setup and process a block without writing the stage loop or wiring intermediate buffers on every call.

## Start from the working caller

Read [composition and execution](architecture.md#composition-and-execution) and the [package boundaries](design/crate-boundaries.md). Trace the wet path in the [stereo chain fixture](../crates/chassis-runtime/tests/support/linked_composition/chain.rs): two independent gain instances around a delayed stage. Identify what the caller does for setup, scratch, per-stage controls and processing. Keep the existing dry/wet mix and its independent oracle outside the serial implementation.

## Implement and verify

- Provide an optional public path for this stereo case using ordinary runtime instances. Validate connections and prepare bounded scratch before processing. Reject a stage requiring an unavailable sidechain. Do not impose composition on single-processor users.
- Run the same stage description with fresh instances offline and in callback mode. Let the caller supply blocks and timed edits. Specify how a rejected block differs from a stage failing after earlier stages have advanced; do not silently retry or promise rollback.
- Exercise the public path in a runnable example and regression tests. Compare the existing 8+8 and 4+6+5+1 schedules, the frame-4 edit emerging at frame 7, the final delayed impulse and independent control state. Measure callback allocation and deallocation and document the work bounds.

Reproduce the reference before changing it:

```sh
cargo test --locked -p chassis-runtime --all-features --test realtime_alloc linked_composition
```

**Done when** both callers use SDK routing rather than their own stage loops, the sample and failure checks pass, and callback bounds are verified. Record the public contract and exact checks, then advance this file to the parallel merge. Leave the render driver, general graph scheduling, plug-in hosting and unrelated DSP utilities for their own workloads.
