# Current task — read compressor gain reduction through silence

[Milestone](roadmap.md#active-milestone--observable-dynamics) · [Detector contract](design/dynamics.md) · [Existing consumer](../crates/chassis-dsp/examples/linked_compressor.rs)

A meter should be able to report the linked compressor’s current reduction without dividing output by input, feeding a probe sample or duplicating the detector. This is an observation of one DSP instance, not an audio-thread publication protocol.

1. Add a read-only `Compressor::gain_reduction_db(&self) -> f64` in `chassis-dsp`. Return the existing nonnegative smoothed reduction in dB, not the target, a linear multiplier, a block maximum or the level after mixing. Use the stored value directly. Do not change processing arithmetic, storage, dependencies or the fixed ratio and time constants.
2. Specify the observation point: zero at construction and reset, the state after the most recent complete frame otherwise. Empty blocks, reads and accepted or rejected threshold edits do not advance history. Clones start with the same reading and evolve independently. The existing finite-input contract applies.
3. Extend the [dynamics tests](../crates/chassis-dsp/tests/dynamics.rs). Check attack and linked release analytically, including a right-only peak followed by actual stereo silence. At 48 kHz, 10 dB initial reduction and 10 ms release, expect `10 × exp(−0.5)` dB after 240 silent frames. Check unity ratio, edit boundaries, reset, partitions and repeated reads. Compare sample bits with an unobserved clone and include reads in the heap probe.
4. Update the existing DSP-only consumer to read the value directly. Retain an independent output-based check on nonzero audio and the analytical reference. Document units and timing in Rustdoc and `docs/design/dynamics.md`. Run release dynamics tests, the committed external consumer check and workspace gates. Record evidence and advance the task.

No new example, telemetry channel, plug-in parameter, GUI, smoothing policy or resampler is needed. Do not expose mutable detector state.
