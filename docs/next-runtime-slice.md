# Current task — design a linear-phase low-pass FIR

[Milestone](roadmap.md#active-milestone--design-a-linear-phase-low-pass-fir) · [Direct filtering](design/fir.md) · [Frequency response](design/measurement.md#frequency-response)

A caller can apply a short impulse response but has to supply every coefficient. A symmetric odd-length low-pass design gives a predictable whole-frame delay for alignment with an unfiltered path.

1. Generate a real, symmetric Blackman-windowed sinc in caller storage for an explicit odd tap count and cutoff in cycles per sample. Normalize for unity DC. Define valid sizes, cutoff meaning, limits and rejection behavior. Keep design independent of the filter and sample rate.
2. Verify symmetry, normalization, passband and stopband examples, group delay away from nulls and impulse placement. Exercise the coefficients with the direct filter and a delay-aligned dry path. Check numerical extremes and heap behavior.
3. Run focused release and workspace checks. Document the tradeoff between tap count, delay, transition width and work. Do not promise a universal stopband level or imply sample-rate conversion.
