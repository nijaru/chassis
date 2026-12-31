# Current task — combine fixed FIR stages in series

[Milestone](roadmap.md#active-milestone--combine-fixed-fir-stages-in-series) · [Direct FIR](design/fir.md) · [Sample peak gain](design/fir.md#sample-peak-gain)

A caller following a fixed low-pass with a four-tap fractional delay can inspect or render the entire path using one convolved impulse response. Multiplying the separate sample peak gains can overestimate the peak of the cascade.

1. Convolve two nonempty finite coefficient slices into caller storage of length N + M − 1 without preparing a processor or allocating scratch. Define length checks, failure behavior and numerical limits. Accept asymmetric and even-length responses. Keep nonlinear and time-varying stages outside the operation.
2. Compare with two direct FIRs in series through both drains and with the product of complex responses. Include the low-pass plus fractional delay case, identity, mute, shifted impulses, cancellation, invalid inputs, overflow and heap behavior. Check combined sample gain against a sign-matched input.
3. Run focused release and workspace checks. Document work and storage costs, rounding differences and why a combined response need not capture intermediate headroom requirements.
