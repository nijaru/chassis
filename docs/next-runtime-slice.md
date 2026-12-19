# Current task — stateful preview checkpoints

Exercise the [active milestone](roadmap.md#active-milestone--stateful-preview-checkpoints) with a caller-owned example using [fixed EQ](design/equalization.md) and [compression](design/dynamics.md). A long source has already been rendered or inspected. Reopening a late selection should not require replaying its entire prefix if matching DSP history is available.

- Use two independently placed PCM streams with different filter settings and overlapping compressor release. Save the processor histories and matching source positions at intervals during a sequential render. Define exactly which sample runs next. Keep checkpoint cadence, storage and edit invalidation with the caller.
- Restore the latest valid checkpoint at or before the requested output. Compare mixed previews with a full render crop and independently rendered branches. Cover off-grid starts, empty selections, boundaries, changed partitions, a transient before selection and repeated out-of-order requests. Verify replay work is bounded by the checkpoint interval when valid history exists.
- Demonstrate that cold start or stale history after an earlier edit changes the result. Fall back to replay when no valid checkpoint exists. Do not infer generic runtime snapshots, persistence or safe plugin cloning from clonable standalone kernels. Do not add a cache service, document format or mixer API.

Record evidence and scope, run applicable workspace checks and advance the roadmap and this file.
