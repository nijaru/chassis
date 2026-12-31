# Current task — read a fractional delay tap

[Milestone](roadmap.md#active-milestone--read-a-fractional-delay-tap) · [Tap order](design/delay.md#tap-order) · [Group delay](design/measurement.md#group-delay)

A caller mixing a dry path with an even-length symmetric FIR needs a half-sample offset beyond the integer delay. Interpolating adjacent samples provides a cheap approximation, but it also changes magnitude. The caller must be able to evaluate that tradeoff.

1. Add a read-only linear interpolation operation for f64 delay history with an explicit current sample for age zero. Define integer and fractional coordinates, invalid and boundary cases, and preserve exact integer reads. Keep history advancement separate, with constant work and no allocation. This is not sample-rate conversion.
2. Verify against independent two-tap FIR references, including startup, wraparound, priming, exact endpoints, arbitrary block schedules, rejection and heap behavior. Measure half-sample group delay and magnitude loss through the Nyquist null. Check the approximation against a parallel even-length symmetric FIR.
3. Run focused release and workspace checks. Document how the caller advances history exactly once per sample, why interpolation is not a transparent delay and where alignment remains the caller’s responsibility.
