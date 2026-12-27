# Current task — verify independent standalone DSP consumption

[Milestone](roadmap.md#active-milestone--standalone-dsp-consumption) · [DSP qualification](design/validation.md#standalone-dsp-qualification) · [Core stability](design/sdk-baseline.md#core-stability-gates)

Test the smallest application workflow from a disposable Cargo project outside the checkout. The existing runtime and CLAP consumer checks do not exercise a dependency on `chassis-dsp` alone.

1. Add a small copyable example. Use the [threshold edit test](../crates/chassis-dsp/tests/dynamics.rs) as a reference for the expected release behavior. Process asymmetric stereo, change the compressor threshold during release and verify continuous output across uneven caller blocks. Keep the example free of component schemas and adapters.
2. Pin the default DSP dependency to the selected local Git commit. Inspect the resolved dependency graph for unwanted runtime, format, device or optional FFT dependencies. Run the release consumer from a clean checkout. Keep the check independent of the CLAP validator and live devices.
3. Integrate with the independent core checks, verify cleanup and failure propagation, and document the exact evidence. Preserve the existing runtime-only, M4 state and packaged walkthrough gates.
