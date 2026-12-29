# Current task — locate a probe in a delayed capture

[Milestone](roadmap.md#active-milestone--locate-a-probe-in-a-delayed-capture) · [Gain reduction from audio](design/measurement.md#gain-reduction-from-audio)

A caller measuring a gain stage from audio must align the captures before comparing samples. The [linked example](../crates/chassis-dsp/examples/linked_compressor.rs) knows its delay is zero. A recording may include unknown leading frames.

1. Locate a known finite probe in a longer recording using a bounded search over whole-frame offsets with full overlap. Report match strength and polarity so callers can judge the result. Define ambiguity, invalid input and silence. Keep this offline operation independent of a processor or FFT.
2. Test known offsets, inversion, scale changes, noise, repeated probes and capture edges. Check an aligned gain measurement against an independent reference and verify heap behavior.
3. Run focused release and workspace checks. Document search cost, probe assumptions and why the result is neither fractional delay nor a general latency guarantee.
