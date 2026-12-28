# Current task — seek through a stateful insert

[Milestone](roadmap.md#active-milestone--stateful-selection-replay) · [Held gain](design/composition.md#held-gain-on-seek) · [Checkpoint precedent](design/composition.md#stateful-preview-checkpoints)

Put a standalone linked stereo compressor ahead of one automated echo path. Determine how much history a late selection needs when the compressor’s release outlasts the echo.

1. Compare a sequential export with a fresh compressor started at the seven-frame preroll boundary. Choose a transient and release that make the missing history audible in the selected samples.
2. Save a caller-owned compressor clone at a known earlier input boundary. Start replay there, restore held gains at that same boundary and rebuild the downstream delays. Use origin replay when no valid checkpoint precedes or coincides with the earliest required echo input.
3. Check bytes, channel readings, actual reads and processing counts across partitions. Include an edit before the checkpoint that requires invalidation. Preserve the existing fixed-echo path, bounded processing storage and failure behavior.
4. Account for checkpoint construction and storage separately from warm replay. Record whether the existing APIs suffice. Avoid a general cache, runtime snapshot protocol or new SDK interface.
