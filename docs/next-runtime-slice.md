# Current task — inter-sample peak measurement

Evaluate the [active milestone](roadmap.md#active-milestone--inter-sample-peak-measurement) for two callers: a headless render measuring a completed stream and a workstation inspecting blocks. Both need to detect peaks missed by [sample peak](design/measurement.md#sample-peak). Applications own ceilings, gain changes, channel aggregation and reporting.

## Establish the reference first

Read [DSP and analysis](architecture.md#dsp-and-analysis), [dependencies](dependencies.md) and [licensing](licensing.md). Check current ITU-R BS.1770 guidance, available reference signals and established implementations. Compare an existing library with a small independent kernel before adding a dependency or accepting code or coefficients. Specify supported rates, interpolation, latency, edges, end-of-stream flushing, peak units and measurable tolerances. Separate an estimate from a qualified standards claim.

## Verify the smallest useful path

- Start with an analytic signal whose sampled peak misses a known maximum. Include silence, isolated impulses at both boundaries, short inputs, varied phases and an independent reference comparison.
- If the method and rights are clear, expose a standalone `chassis-dsp` path. Compare completed batch and partitioned streams, reset, independent channel history and finalization. Check callback bounds and allocation separately from numerical accuracy.
- If reference or rights questions prevent implementation, document the exact blocker rather than shipping an unverified meter. Do not add a limiter, loudness policy, general resampler or file backend.

Record the decision and evidence in the measurement contract, run applicable workspace checks and advance the roadmap and this task file.
