# Current task — add a mono source to a stereo bus

[Milestone](roadmap.md#active-milestone--add-a-mono-source-to-a-stereo-bus) · [Audio block mixing](design/gain.md#audio-block-mixing) · [Crossfade gains](design/gain.md#crossfade-gains)

A mono source with a moving pan needs two gains per frame. Add its contributions directly to the existing left and right mixes without constructing a stereo copy or overwriting previous sources.

1. Provide allocation-free planar accumulation with fixed or per-frame left/right gains. Validate all lengths before either destination changes. Compare with the existing block mixer and stereo traversal. Keep pan law, schedule generation and bus clearing with the caller.
2. Verify independent scalar sums on nonzero buses, multiple sources, polarity, hard left and right, center energy and headroom. Exercise a moving schedule across block partitions, empty and malformed slices, preservation on failure and heap behavior.
3. Run focused release and workspace checks. Document how to reuse crossfade laws for mono panning and why adding to a bus differs from crossfading between two sources.
