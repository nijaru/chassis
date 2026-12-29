# Current task — measure settling in a finite capture

[Milestone](roadmap.md#active-milestone--measure-settling-in-a-finite-capture) · [Step crossings](design/measurement.md#step-crossings)

A [first crossing](../crates/chassis-dsp/tests/step.rs) counts even if the trajectory immediately reverses. To judge when a measurement window can begin, a caller also needs to know whether the observed response stayed near its target.

1. Locate the first frame of the final uninterrupted run within a caller-selected dB tolerance of a known target. Require a minimum number of observed frames in the band. Keep frame numbering consistent with step crossings and distinguish invalid data from insufficient evidence.
2. Check boundary equality, overshoot, late excursions, short captures, non-finite data and analytical compressor examples. Verify heap behavior. Do not infer behavior beyond the capture.
3. Run focused release and workspace checks. Document the difference between first crossing, observed settling and an assumed time constant.
