# Current task — measure a gain-reduction step

[Milestone](roadmap.md#active-milestone--measure-a-gain-reduction-step) · [Dynamics](design/dynamics.md)

The [compressor timing checks](../crates/chassis-dsp/tests/dynamics.rs) predict a detector response from its settings. For a measured envelope, a caller instead needs to locate a crossing without assuming the detector follows that exponential model.

1. Measure the first sample boundary where a captured dB trajectory closes a caller-selected fraction of the gap from a known pre-step value to a known target. Support attack and release without a processor dependency. Define sample origin, invalid inputs, overshoot and a missing crossing. Keep units in frames.
2. Check instantaneous and finite compressor steps against analytical boundaries, including a fractional rate. Use independent non-exponential and nonmonotonic trajectories. Preserve the distinction between observed crossing and a fitted time constant.
3. Run focused release and workspace checks, verify heap behavior and document sample resolution and capture assumptions.
