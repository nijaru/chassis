# Current task — independent source tails

Extend the [active milestone](roadmap.md#active-milestone--independent-source-tails) from fixed-delay [independent inputs](design/composition.md#independent-callers) to independently placed sources with different end times, processing latency and audible finite tails. The application owns source ranges, summing, selection and publication. The SDK owns timing and valid processing ranges.

Read [architecture](architecture.md#realtime-and-failure-boundaries), [runtime](design/runtime.md), [composition](design/composition.md) and `crates/chassis-runtime/examples/aligned_inputs.rs`. Trace `RenderPlan` drain and cancellation behavior before changing any contract.

- Use a deterministic fixture with delayed direct sound and a later echo. Include a short source whose echo overlaps another active source and a source whose echo extends beyond the last input. Compare to hand-placed impulses and separately rendered branches. Preserve intentional placement offsets and compensate each processor latency exactly once.
- Verify output length, final samples, an overlap preview and a tail-only preview across uneven partitions, including a block straddling a source end. Do not renew a tail budget from successive snapshots. Check a short drain budget and cancellation return incomplete status rather than a successful mix.
- Prefer existing APIs. If execution arithmetic is duplicated, identify the shared SDK responsibility before extracting anything. Do not introduce a timeline, general mixer, new effect catalog or file backend. Separate callback bounds from offline evidence.

Record evidence and any contract changes, run applicable checks and advance the roadmap and this file.
