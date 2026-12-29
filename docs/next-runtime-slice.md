# Current task — measure direct FIR processing costs

[Milestone](roadmap.md#active-milestone--measure-direct-fir-processing-costs) · [Direct filtering](design/fir.md#cost-and-limits) · [Low-pass response](design/validation.md#blackman-low-pass)

Longer filters can narrow the transition but increase work per frame. Measure the prepared streaming path used by the standalone split before proposing optimizations.

1. Add a reproducible chassis-dsp benchmark for direct filtering and complementary splitting at 33, 65 and 129 taps with representative block sizes. Keep setup, design and input generation out of the timed region. Consume both outputs and preserve history across blocks.
2. Provide a verification-only run that checks results against an independent reference. Account for any input copies or other work included in timings. Keep correctness and heap probes separate from timing.
3. Run repeated release-profile measurements and workspace checks. Report environment, variation and cost per frame, without inferring hard realtime deadlines. Use the evidence to decide whether a specific optimization warrants investigation.
