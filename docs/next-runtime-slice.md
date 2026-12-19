# Current task — alternate renders through shared processing

Exercise the [active milestone](roadmap.md#active-milestone--alternate-renders-through-shared-processing) with a caller comparing two input versions under identical downstream settings. One use is auditioning a [local PCM repair](design/repair.md); another is rendering a mix with one source excluded. Keep version identity, routing, audition, level matching and choice of edit in the caller.

Read [stateful preview checkpoints](design/composition.md#stateful-preview-checkpoints) and the [compressor contract](design/dynamics.md). Use the existing sample kernels and caller-owned buffers before proposing new APIs.

- Compare independently rendered original and alternate mixes through a linked stereo compressor. Prove why subtracting a stem after nonlinear processing does not reproduce a render without it. Include a linear control where subtraction does work.
- Share only demonstrably identical prefix history, clone it before the first changed input, and compare both branches with full fresh renders under different block schedules. If a source is excluded from the beginning, do not borrow downstream history accumulated with it present.
- Check local input write boundaries separately from downstream differences during release. Preserve original inputs and repeat comparisons in either order. Keep this an execution example unless a concrete reusable gap emerges; no mixer, document model, automatic detector or generic runtime snapshots.

Record evidence in the owning design document, run applicable checks, and advance the roadmap and this file.
