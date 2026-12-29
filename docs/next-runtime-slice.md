# Current task — apply a short impulse response

[Milestone](roadmap.md#active-milestone--apply-a-short-impulse-response) · [Delay lines](design/delay.md) · [Response measurement](design/measurement.md#frequency-response)

The [delayed mix reference](../crates/chassis-runtime/examples/support/delayed_mix.rs) scatters samples to two known destinations. Sparse echoes need only a few taps. A caller applying a short measured or designed impulse needs a general operation over the coefficient slice.

1. Provide standalone direct FIR filtering for caller-supplied real coefficients. Define coefficient order, setup validation, ownership, history, reset and finite drain. Keep work bounded by the prepared tap count, without an FFT, runtime or per-block allocation.
2. Check impulse and arbitrary input against independent linear convolution, including a sparse delay and echo, asymmetric coefficients, one tap, partitioning, independent channels, empty blocks and final drain. Compare a measured response with the supplied coefficients. Check heap behavior separately.
3. Run focused release and workspace checks. Document cost and numerical limits. Do not replace efficient sparse delay paths with dense filtering or assume all filters have the same phase delay.
