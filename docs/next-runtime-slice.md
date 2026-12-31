# Current task — reduce fractional-delay passband loss

[Milestone](roadmap.md#active-milestone--reduce-fractional-delay-passband-loss) · [Linear taps](design/delay.md#linear-fractional-taps) · [FIR headroom](design/fir.md#sample-peak-gain)

At 1.5 samples of delay a linear tap attenuates a quarter-rate tone by about 3 dB. Four-point Lagrange interpolation can reduce this loss at the same alignment, at the cost of negative side taps and possible overshoot.

1. Generate a standalone four-tap f64 FIR response for a fixed delay of 1 + u samples, u in 0..=1. Return coefficients usable by the existing direct FIR and analysis operations without allocating history. Specify order, exact integer endpoints and invalid fractions. Keep scheduling, extra integer delay and sample-rate conversion out of scope.
2. Check reproduction of constant through cubic inputs, symmetry under reversed fraction, half-sample phase and magnitude against independent references, and group delay away from the midpoint. Compare with the existing linear tap at the same delay. Measure worst-case sample gain and demonstrate it on a bounded input. Check heap behavior.
3. Run focused release and workspace checks. Document minimum delay, headroom and the limits of the approximation, including the half-sample Nyquist null.
