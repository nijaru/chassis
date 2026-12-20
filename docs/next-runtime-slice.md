# Current task — switching between aligned stateful paths

[Milestone](roadmap.md) · [Seek evidence](design/validation.md#stateful-playback-after-a-seek) · [Parallel merge](design/composition.md#parallel-stereo-merge)

Compare two independently prepared paths with different latency and stateful responses. Use continuous renders of each as references. Select between them at a common presentation position after a seek, then switch back. Keep switching policy in the test caller.

- Reconstruct history and align both paths before selection. Vary callback partitions and place a switch inside a block. Compare the samples on both sides of each switch and drain with the corresponding reference slices.
- Show what goes wrong when a path starts cold or compensation is stale. Separate switching between warm paths from replacing a reset plan. Verify failed preparation leaves the previous audio and timing intact.
- Bound process work and storage independently of replay length. Keep preparation, replay setup and retirement off audio. Do not infer click-free behavior from sample alignment.

Reuse existing fixtures. Record results and advance this task; no public graph, preset workflow or transition API is required.
