# Current task — track phase for periodic modulation

[Milestone](roadmap.md#active-milestone--track-phase-for-periodic-modulation) · [Mono sends](design/stereo.md#mono-sends) · [Coherent test tones](design/measurement.md#coherent-test-tones)

A repeating pan or gain control needs one shared phase per frame. Its rate can change without restarting the cycle. Unlike a coherent measurement tone, the control need not complete an integer number of cycles in a capture.

1. Provide a standalone, allocation-free phase accumulator in turns with an explicit initial phase, signed increments in cycles per frame, readout and reset. Specify wrap, sample ordering, representable rate limits and failure behavior. Keep waveform choice, sample-rate conversion and routing outside the operation.
2. Check forward and reverse wrap, zero rate, rate changes, long runs, small increments, invalid updates and heap behavior. Compare against independently indexed phases and drive a periodic stereo pan across block partitions.
3. Run focused release and workspace checks. Document precision, when to advance relative to reading and why the existing coherent tone remains useful for measurement.
