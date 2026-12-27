# Current task — standalone streaming spectral analysis baseline

[Milestone](roadmap.md#active-milestone--standalone-dsp-foundations) · [Spectral contract](design/spectral.md) · [Qualification policy](design/validation.md#standalone-dsp-qualification)

Measure the existing f64 `Analyzer` without changing its framing, FFT backend or public API. Unlike the [linked compressor](design/validation.md#standalone-linked-compressor-baseline), a push may emit zero or several windows. Measure work per input sample and per emitted window. Do not force this workload into an in-place processor interface.

1. Use deterministic broadband input with a partial final hop. Compare 32, 128, 512 and 2,048 sample pushes at two representative FFT sizes. Verify every emitted position and complex spectrum against a continuous reference including `finish`. Keep the existing independent spectral tests and add a correctness-only CI preflight.
2. Exclude planning and input preparation from streaming measurements. Consume results, specify visitor cost, separate finalization and distinguish pushes by emitted window count. Compare `spectral` and `spectral-simd` with matched inputs and interleaved runs. Do not infer instruction selection from a feature name.
3. Record exact commands, revision, conditions, spread, numerical and resource checks and limitations in [validation](design/validation.md). Keep wall-clock thresholds out of CI.

Reproduce any correctness defect before optimizing. Otherwise review the three baselines against actual caller costs and select the first justified DSP interface experiment. No device, DAW or adapter changes required.
