# Current task — quantify FIR sample headroom

[Milestone](roadmap.md#active-milestone--quantify-fir-sample-headroom) · [Filter limits](design/fir.md#cost-and-limits) · [Complementary bands](design/fir.md#complementary-bands)

The 65-tap preview filter at 0.125 cycles/sample has unity DC gain. Summing absolute coefficients gives about 1.57 for low and 2.07 for high. A caller budgeting headroom before band processing cannot infer those peaks from DC or the recombined output.

1. Provide standalone analysis of worst-case linear sample gain for a finite response and its aligned complement. Reuse the existing coefficient and center rules. Avoid allocating a second response or preparing a processor. Specify accuracy, invalid inputs and overflow.
2. Construct bounded sign-matched sequences that attain each gain in exact arithmetic and check actual direct and split outputs. Cover asymmetric direct taps, one tap, mute, cancellation, very small and large values and heap behavior.
3. Run focused release and workspace checks. Distinguish this time-domain gain from sinusoidal response, intersample peaks and a guaranteed floating-point safety margin. Leave gain policy to callers.
