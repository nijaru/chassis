# Current task — stream placed PCM sources into a metered export

[Milestone](roadmap.md#active-milestone--stream-placed-sources) · [Source timing](design/composition.md#independent-source-tails) · [Export evidence](design/validation.md#metered-stereo-export)

Replace the export example's assumption that every input sample is resident. Keep declared clip lengths, placement, a common sample rate and finite effects. This is offline work: no background worker, live device, codec or new SDK I/O interface.

1. Feed two independently chunked stereo PCM readers through fixed scratch. Read only each clip's intersection with the current input interval. Silence outside a clip or during drain must not consume input. A short read within a sample or frame does not imply silence.
2. Verify audio, counts and meters against the resident reference across uneven reads and render schedules. Include a generated long stream with bounded source and destination storage. Check heap activity separately from I/O behavior.
3. Reject premature EOF and explicit read failures without publishing a completed summary. Check retained output prefixes and fresh replay. Preserve cancellation, cutoff, short-write and flush failure coverage.
4. Record which placement or buffering rules recur before proposing shared helpers. Leave sample-rate conversion and unknown-length sources for separate decisions.
