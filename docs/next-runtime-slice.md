# Current task — route one edit stream through a mixed path

[Milestone](roadmap.md#active-milestone--mixed-audio-execution) · [Mixed path](design/composition.md#caller-owned-mixed-path) · [Threshold edits](design/dynamics.md#threshold-changes)

The [delayed trial](design/validation.md#delayed-mixed-path) schedules one threshold and one gain edit separately. Check whether a caller can route a single bounded, ordered stream of source-frame steps to both processors without serializing the compressor as a component.

1. Use the existing mixed example. Exercise repeated and coincident threshold and gain steps, including at the first and last frames of a block. Preserve source order within each destination. Compare both lanes and completed settings with a direct reference under uneven offline and realtime-mode partitions.
2. Keep gain events relative to their actual processing block. Test capacity and ordering rejection before advancing either processor. Do not publish a partial caller block if a later edit fails. Preserve the distinction between correctable preflight errors and failure after history advances. Check heap traffic and bound work by frames and edits.
3. Compare with existing managed routing. Record which parts of admission, scheduling and recovery the caller had to implement. Keep this experiment local to examples and tests; do not introduce a timeline, graph or public control trait. Run focused release, routing and composition regressions.
