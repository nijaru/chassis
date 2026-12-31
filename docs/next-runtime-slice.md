# Current task — transform stereo channels in place

[Milestone](roadmap.md#active-milestone--transform-stereo-channels-in-place) · [Planar stereo](design/stereo.md#planar-blocks) · [Audio block mixing](design/gain.md#audio-block-mixing)

A channel swap, stereo width change or two-channel downmix needs both original inputs for each output. Two successive in-place mono mixes can overwrite a needed input.

1. Apply a fixed two-by-two linear gain matrix to a stereo frame and to equal-length planar blocks in place. Define row and channel order, length checks and numerical assumptions. Reuse planar traversal without weakening the existing mid/side midpoint arithmetic. Keep routing and gain scheduling outside the kernel.
2. Check identity, swap, polarity inversion, mono averaging, width changes and an asymmetric matrix against independent references. Cover partitions, empty and mismatched slices, worst-case row gains and heap traffic.
3. Run focused release and workspace checks. Document how to derive width coefficients from mid/side gains and why matrix rows must read the same original frame.
