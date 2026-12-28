# Current task — inspect a prepared peaking EQ response

[Milestone](roadmap.md#active-milestone--inspect-a-prepared-eq-band) · [Fixed peaking EQ](design/equalization.md) · [Independent response references](../crates/chassis-dsp/tests/eq.rs)

A caller inspecting the gain and phase of a configured [PeakingEq](../crates/chassis-dsp/src/eq.rs) currently has to repeat the design equations or render and analyze an impulse. The latter depends on settling time and must not disturb live history.

1. Provide a small read-only response query using the prepared coefficients. Choose explicit frequency units and a representation usable without the optional FFT dependency. Specify the valid domain, endpoints, bypass and nonfinite input behavior. Keep this separate from sample processing, coefficient edits and UI policy.
2. Compare against the existing independent analog prototype and measured impulse response. Test center gain, inverse pairs, DC, Nyquist, high Q and near-edge settings. Distinguish numerical conditioning from ordinary-case error bounds. Check state preservation and heap activity.
3. Run focused release tests and EQ benchmark correctness checks, rustdoc and workspace gates. Document the API, numerical limits and evidence. Do not add a plotting framework or general filter family.
