# Current task — reject DC in a continuous stream

[Milestone](roadmap.md#active-milestone--reject-dc-in-a-continuous-stream) · [Mean and centered RMS](design/measurement.md#mean-and-centered-rms) · [Frequency response](design/measurement.md#frequency-response)

A caller feeding a biased stream into a compressor or a mix needs a causal way to reject DC. Per-block mean subtraction changes the result with the block size. A first-order high-pass can preserve history across arbitrary blocks without buffering the recording.

1. Provide a standalone f64 first-order high-pass for one channel, with a caller-selected half-power cutoff in cycles per sample and unity gain at Nyquist. Support samples, in-place blocks and reset. Define startup, stable representable limits, headroom and tail behavior. Keep cutoff choice and channel policy outside the filter.
2. Verify against independent step and sinusoidal references, including DC rejection, cutoff gain, phase and Nyquist. Check low cutoffs, invalid inputs, state reset, arbitrary partitions and heap behavior. Distinguish finite capture error from the ideal response.
3. Run focused release and workspace checks. Document why this changes low-frequency content and phase rather than simply removing the mean of a selection.
