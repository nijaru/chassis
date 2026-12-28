# Current task — separate the offline export walkthrough from its checks

[Milestone](roadmap.md#active-milestone--a-readable-offline-export-example) · [Export contract](design/composition.md#metered-stereo-export) · [File publication](design/validation.md#staged-file-export)

The aligned example now spans more than 2,000 lines including fixtures, reference calculations and failure cases. Make one ordinary render easy to follow without giving up that coverage.

1. Trace the minimal caller path from two placed inputs through a metered export to one checkpoint-backed selection. Keep the runnable example focused on that path. Reuse the existing processor and renderer rather than maintaining a second implementation.
2. Move verification-only machinery out of the normal run. Keep independently named regression checks for origin versus seek, held controls, stateful replay, staged publication, failure handling and heap bounds. Verify Cargo still discovers them in both workspace configurations.
3. Update reader-facing commands and source links. Distinguish what the example runs from what requires tests. Confirm identical samples, measurements and processing counts against the current reference cases.
4. Keep this within the examples and tests. No public facade, new dependency or new file format is needed.
