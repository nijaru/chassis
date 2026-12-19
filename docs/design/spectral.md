# Short-time spectral analysis and reconstruction

Enable `chassis-dsp`'s optional `spectral` feature. [`Analyzer` and `Transform`](../../crates/chassis-dsp/src/spectral.rs) share framing for one stream of finite mono `f64` PCM. The former only analyzes. The latter lets the caller change complex bins before synthesis. Keep a separate plan per independent channel. Applications own sample rate, time coordinates, selections, channel aggregation, band boundaries, masks and file I/O.

## Finite selections

Choose a power-of-two length `N` from 2 through 65,536 and let `H = N/2`. Frame `j` starts at `jH − H` relative to the first supplied sample. Use zero outside the supplied interval. For `L > 0` there are `ceil(L/H) + 1` frames; empty input emits none. The half-sample-shifted sine window is `w[i] = sin(π(i + 0.5)/N)` for `0 ≤ i < N`. Every source sample lies in two windows whose squared weights sum to one, including the first and last samples.

`push` accepts arbitrary partitions. Call `finish` with the same visitor or edit to include a partial hop and the final overlap. It then resets the plan. `reset` alone abandons pending work. A zero-padded selection is not a preview of a larger transform: cropping the latter requires the same frame grid and surrounding signal.

## Energy and phase

`Spectrum::bins` exposes the unscaled negative-exponent DFT of windowed input in ascending order `k = 0..=H`. Phase is relative to the frame start, not the center. Bin centers are `k × sample_rate / N` Hz. `Spectrum::energies` returns `|X[k]|² / N` at DC and Nyquist and twice that for interior bins, accounting for negative frequencies. Sum over frames and the chosen bins, then divide by **original sample count** for band mean square. Across all bins this equals time-domain mean square. This is neither power per Hz nor a sinusoidal amplitude calibration. Use ordinary audio magnitudes with headroom for transforms and squaring.

## Synthesis and cost

`Transform` discards imaginary DC and Nyquist, mirrors the other bins by conjugation, divides the inverse by `N`, applies the same window and adds overlaps. It emits the preceding hop only when complete, cropping to exactly `L` samples. Without finalization the first output hop requires `N` input samples. Subsequent hops require `H` more. This is offline block delivery, not a component latency declaration.

Setup allocates plans, the window, input history, bins, FFT scratch and (for synthesis) one overlap. Forward and inverse reuse the same bins and scratch. Storage does not grow with selection duration. Callbacks borrow slices synchronously. Reset or discard the plan if a visitor unwinds. Neither callback deadlines nor realtime safety have been qualified. See [backend review](../dependencies.md#optional-spectral-backend).

## Evidence

`cargo test --release --locked -p chassis-dsp --features spectral --test spectral` runs the [numerical checks](../../crates/chassis-dsp/tests/spectral.rs). Independent [SciPy ShortTimeFFT](https://docs.scipy.org/doc/scipy/reference/generated/scipy.signal.ShortTimeFFT.html) 1.18.1 with the same sine window, `phase_shift=None`, `N=64` and `H=32` produced matching complex bin 3 across five frames of `cos(0.37 n)` for 97 samples (absolute tolerance `1e−12`). SciPy inversion at lengths 32, 33, 64 and 97 had maximum sample error below `5e−16`.

Rust checks include silence, DC, Nyquist, an off-bin tone, both endpoint impulses, empty and short signals, partial hops, arbitrary partitions, independent time-domain energy, and per-bin impulse energy. Complementary attenuation and removed audio recombine within `1e−12` per sample. These tolerances describe the fixtures, not all signals. Workspace checks passed with 454 default and 476 all-feature tests, formatting, warning-denied Clippy and rustdoc, all-feature cargo-deny and cargo-machete.
