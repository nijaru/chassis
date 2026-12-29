# Current task — split a signal into complementary bands

[Milestone](roadmap.md#active-milestone--split-a-signal-into-complementary-bands) · [Blackman low-pass](design/fir.md#blackman-low-pass)

The [alignment check](../crates/chassis-dsp/tests/low_pass.rs) delays an unfiltered copy alongside a low-pass FIR. A two-band processor needs the filtered output and its complement, but the FIR history already contains the aligned input.

1. Produce a linear-phase low/high split from one low-pass convolution and one shared history. Establish the center delay at preparation. Keep sample and block processing allocation-free, and define reset, drain, rejected buffers and channel history. Keep band processing and mix policy with the caller.
2. Verify both bands against independent convolution, then sum them against a delayed dry reference. Check impulse placement, polarity, DC, transition and stopband examples, arbitrary partitions, reset, drain, invalid input and heap behavior.
3. Run focused release and workspace checks. Document reconstruction error and distinguish complementary amplitude from a constant-power split or a zero-latency crossover.
