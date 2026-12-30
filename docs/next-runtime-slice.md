# Current task — measure correlation between aligned streams

[Milestone](roadmap.md#active-milestone--measure-correlation-between-aligned-streams) · [Probe alignment](design/measurement.md#probe-alignment) · [Blockwise comparison](design/measurement.md#blockwise-comparison)

A caller combining two rendered paths or checking stereo polarity needs to distinguish reinforcement, cancellation and orthogonality over a common interval. Separate RMS values omit the cross term. A probe search is unnecessary once the streams are aligned.

1. Measure the signed normalized dot product without mean subtraction on aligned slices and across consecutive blocks. Use bounded state without heap allocation. Specify empty and silent inputs, unequal lengths, invalid samples, reset, retry and numerical range. Keep alignment and window choice with the caller.
2. Compare with independent references for identical, inverted, orthogonal and partially correlated inputs, including unequal channel levels and extreme scales. Verify partitions, heap behavior and the relation to measured sum and difference energy. Preserve probe-search semantics.
3. Run focused release and workspace checks. Document why zero correlation differs from an undefined reading and why correlation alone does not predict peak headroom or mono level.
