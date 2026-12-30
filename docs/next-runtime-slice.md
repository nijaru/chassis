# Current task — combine fixed band gains into one response

[Milestone](roadmap.md#active-milestone--combine-fixed-band-gains-into-one-response) · [Complementary bands](design/fir.md#complementary-bands) · [Headroom](design/fir.md#sample-peak-gain)

The two band maxima do not predict the peak of their sum. With fixed linear gains, the weighted sum is itself an FIR. A caller can reuse the resulting coefficients for filtering, frequency response and sample peak analysis.

1. Derive the combined response in caller storage from an odd symmetric response and two finite linear gains. Preserve the center alignment, avoid heap allocation and leave storage unchanged on rejection. Keep gain choice and time-varying processing outside this operation.
2. Compare against separately weighted split outputs through drain. Check equal gains, band isolation, inversion, mute, cancellation, overflow and headroom on sign-matched inputs. Distinguish mathematical equivalence from bitwise equality.
3. Run focused release and workspace checks. Document the scope, conditioning limits and how to inspect the combined response with the existing analysis operations.
