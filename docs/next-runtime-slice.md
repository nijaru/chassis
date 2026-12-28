# Current task — stop after a requested presentation range

[Milestone](roadmap.md#active-milestone--bounded-selection-rendering) · [Block delivery](design/composition.md#block-delivery) · [Streamed sources](design/validation.md#streamed-placed-sources)

The metered export can crop its output but still reads and processes the full source. Demonstrate a distinct selection-only operation for these fixed-latency paths. Preserve the existing complete-project export and its failure rules.

1. Replay from the common origin for history, then stop at the exact processing boundary needed for the requested presentation end. Keep input, trim and drain counts distinct. Do not read later blocks just to fill a partition. Handle empty ranges and requests beyond the known presentation end explicitly.
2. Compare bytes and per-channel measurements with crops of the full reference. Test early selections, overlap and tail-only ranges under uneven schedules. Use reader positions and an injected failure just past the required input to prove that a short selection avoids unrelated work.
3. Require every requested frame and a successful flush before publishing a selection. Preserve cancellation, read errors, sink failures and bounded storage. A completed selection must not masquerade as a completed full drain.
4. Start with caller-owned scheduling. Record any duplicated timing logic or missing driver capability before proposing an SDK contract change. Leave random access, checkpointing, codecs and changing latency outside this step.
