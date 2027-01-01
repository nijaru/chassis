# Current task — read sine and cosine from periodic phase

[Milestone](roadmap.md#active-milestone--read-sine-and-cosine-from-periodic-phase) · [Periodic phase](design/phase.md) · [Coherent tones](design/measurement.md#coherent-test-tones)

A position one tick below a quadrant can round to the axis as an f64. Multiplying a rounded turn value by 2π before calling sine and cosine can also introduce leakage at exact axes. Callers need a pair of quadrature signals from the same phase.

1. Expose a read-only sine and cosine pair from the stored phase. Reduce near quadrant boundaries before converting to floating point. Compare with existing Fourier arithmetic and share it where appropriate. Keep advancement, amplitude, scheduling and routing separate.
2. Verify exact axes, single-tick offsets, quadrant signs, energy and phase symmetry, including reverse rates and changing rates. Compare a coherent grid with an independent reference, exercise a linked modulation render across block partitions and check heap activity.
3. Run focused release and workspace checks. Document ordering, phase convention, numerical limits and the distinction between accurate waveform evaluation and rate quantization.
