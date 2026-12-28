# Current task — drive the compressor from an external key

[Milestone](roadmap.md#active-milestone--external-compressor-detection) · [Detector contract](design/dynamics.md) · [Standalone processor](../crates/chassis-dsp/src/dynamics.rs)

A caller ducking stereo audio should be able to use a separate mono or linked stereo key. Today the detector always sees the program material. Feeding the key through a second compressor and inferring the gain from its output fails during silence and duplicates work.

1. Choose the smallest direct operation that lets the caller apply the existing smoothed gain to independent program samples. Compare a detector step returning a linear multiplier with keyed frame methods. Trace mono and stereo use, including a silent key and silent program. Keep routing, key selection and wet/dry mixing outside DSP.
2. Advance the same history exactly once per frame. Specify the finite input domain, linking rule and how switching between self and external detection interacts with threshold edits, reset and the current dB reading. Preserve the convenience and arithmetic of ordinary self-detection.
3. Extend the [dynamics tests](../crates/chassis-dsp/tests/dynamics.rs). Verify matching keys reproduce self-detected samples and reduction, a right-only key ducks both channels equally, a silent key releases even over a loud program, and a silent program does not freeze detection. Check partitions, edits, reset, unity ratio and heap behavior. Demonstrate direct use without a component.
4. Run release dynamics checks, the compressor benchmark’s correctness preflight, the isolated DSP consumer and workspace gates. Record evidence and advance the task.

Do not add a routing graph, runtime sidechain policy, new dependency or plug-in export.
