# Current task — spectral preview equivalence

Exercise the [active milestone](roadmap.md#active-milestone--spectral-preview-equivalence) with a caller-owned example using the optional [spectral contract](design/spectral.md). A user previews a short region of a longer processed signal. Replaying the entire signal is a reference, not the desired cost for this finite-support edit.

- Apply a deterministic time-varying bin attenuation keyed to the original frame grid. Use a source with transients just outside the requested interval. Keep mask semantics and selection ownership in the example.
- Derive the smallest hop-aligned source span sufficient for those output samples, including lookbehind and lookahead. Retain absolute frame identity, clip reads at source boundaries and crop output exactly. Only claim bounded context for frame-local edits, not an arbitrary stateful visitor.
- Compare to a full render for off-grid, empty, first, last, single-sample and partial-hop intervals under varied input partitions. Include a negative control showing why transforming a cold selection is wrong. Verify bounded input work as source duration grows.
- Prefer existing APIs. Only extract reusable arithmetic if the example exposes a real execution contract. Do not add a timeline, edit document, file backend or mask format.

Record evidence in the spectral contract, run applicable workspace checks and advance the roadmap and this file.
