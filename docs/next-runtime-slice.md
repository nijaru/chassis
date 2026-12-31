# Current task — mix aligned audio blocks

[Milestone](roadmap.md#active-milestone--mix-aligned-audio-blocks) · [Crossfade gains](design/gain.md#crossfade-gains) · [Parallel FIR mixes](design/fir.md#fixed-parallel-mixes)

A fixed FIR mix cannot express a moving fade or independent sources. Callers need to apply the same gain pair to both channels without advancing a control twice or allocating a third audio block.

1. Provide standalone in-place mixing of two equal-length audio slices with fixed or per-frame linear gain pairs. Keep gain generation, alignment and channel linking separate. Define length checks, numerical assumptions and failure behavior. Avoid allocation and unnecessary passes over audio.
2. Compare with independent scalar renders for fixed gains, polarity inversion, mute, dry/wet and moving crossfades. Reuse a gain schedule on linked stereo channels, check block partitions, malformed lengths, empty slices, endpoint behavior, headroom and heap traffic.
3. Run focused release and workspace checks. Document how a caller drives the mix from a ramp, and distinguish signal processing costs and numerical guarantees from offline FIR coefficient design.
