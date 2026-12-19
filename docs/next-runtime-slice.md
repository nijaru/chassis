# Current task — standalone dB gain envelope

A sequential PCM renderer currently locates the surrounding points and converts dB to linear gain on every frame, even across long holds. A disposable ordered cursor produced identical stereo WAVs with fewer searches and conversions. The [next change](roadmap.md#active-milestone--consumer-driven-fixes) is to make that operation reusable in `chassis-dsp`, without a component, parameter schema or project clock.

- Check strictly increasing frame positions and representable combined gains at setup. Preserve constant trim with no points, hold the first and last values outside the point range, and interpolate linearly in dB between points. Convert the sum of trim and envelope to amplitude, not the other way around.
- Advance sequentially without per-frame searches or allocation. Support starting at an arbitrary position without replaying the prefix. Compare with direct evaluation at original frame coordinates, not a recursively accumulated multiplier. Keep input storage and conversion costs explicit.
- Verify exact anchors, empty and one-point inputs, long holds, adjacent points, rejected settings, irregular partitions and out-of-order crops. Measure sparse and dense cases in release mode. Keep numerical, allocation and timing evidence separate.

Applications own authored points, time mapping, fade curves and endpoints, pan law and placement. Do not change runtime event semantics or add an SDK clip type. See [layer ownership](architecture.md#layers-and-packages) and [parameter automation](design/parameters-state.md).
