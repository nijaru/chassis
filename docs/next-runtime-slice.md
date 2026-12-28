# Current task — stage a file-backed stereo export

[Milestone](roadmap.md#active-milestone--staged-file-export) · [Metered export](design/composition.md#metered-stereo-export) · [Checkpoint publication](design/composition.md#checkpoint-capture-during-export)

A failed write can leave part of a stereo frame. A failed flush can leave every byte. Exercise the caller’s publication boundary with real files in a disposable test directory.

1. Start with a known destination and a saved compressor checkpoint. Use the existing raw PCM render path with a newly created sibling staging file. Never truncate the destination to begin an attempt.
2. Publish the completed output before replacing the caller’s readings and checkpoint. Distinguish render, flush and final file-operation failures. Keep filesystem setup, cleanup and publication outside the processing loop.
3. Verify successful replacement byte for byte. Exercise cancellation after writing a prefix, a write or flush error and a failed final publication. Check that the old destination and saved result survive, no owned staging file leaks and a fresh retry succeeds.
4. Document tested platform semantics and limits. Do not claim crash durability, cross-filesystem replacement or callback-safe I/O. Keep this a headless caller example without new dependencies, codec work or a public SDK sink API.
