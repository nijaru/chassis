# Short PCM gaps

[`interpolate_cubic`](../../crates/chassis-dsp/src/repair.rs) fills a caller-identified gap of **one to four samples** in mono `f64` PCM. Use it for a small damaged or missing span when nearby audio is locally smooth. It does not detect damage, distinguish clicks from legitimate attacks, or decide whether the replacement sounds better. At 48 kHz the longest gap is about 83 microseconds, not a missing device buffer.

## Contract

Pass a half-open range `[start,end)` with two known finite samples on each side. Only those four neighbors are read. Values inside the gap, including NaNs, have no influence. Empty, reversed, out-of-bounds or longer ranges, missing context, non-finite neighbors and arithmetic overflow return `GapError` without writing. Four stack slots hold the candidate until all samples are finite. No allocation, runtime or transform backend is needed.

Apply independently per channel. A successful call changes no bits outside its range. If several edits must share the original context or commit together, stage them against an unchanged source in the application. Downstream EQ, compression or normalization can change later samples even though the repair itself is local.

## Method and limits

Put the four known samples at positions −1, 0, h, h+1, where h is gap length plus one. Let I be the line between the inner samples and O the line between the outer samples. Evaluate `I(x) + (I(x) − O(x)) × x(h−x)/(h+1)` for x from 1 through h−1. This cubic equals I at the inner knots and O at the outer knots. It reproduces polynomials through degree three in exact arithmetic.

There is **no clipping or monotonicity guarantee**. For the supported lengths the correction factor is at most one, so the result can reach three times the largest neighbor magnitude in exact arithmetic. Four missing samples between equal unit values with zero outer neighbors produce a peak of 2 instead of a flat plateau. A transient entirely inside a gap surrounded by silence is unrecoverable. Never use this as automatic click removal.

[Audacity Repair](https://manual.audacityteam.org/man/repair.html) also relies on surrounding context but supports a different scope. For a numerical comparison, withhold four samples of a unit sine at 48 kHz across 64 uniformly spaced phases. The table gives RMS sample error / RMS error in the two boundary steps. Since the outside samples are unchanged, the latter equals RMS error at the first and last withheld samples.

| Frequency | Linear | Hermite | PCHIP | Four-point cubic |
| --- | ---: | ---: | ---: | ---: |
| 1 kHz | 0.0306 / 0.0240 | 0.00558 / 0.00450 | 0.0131 / 0.0104 | 0.000498 / 0.000342 |
| 4 kHz | 0.425 / 0.330 | 0.0562 / 0.0476 | 0.319 / 0.240 | 0.108 / 0.0740 |
| 16 kHz | 0.949 / 1.122 | 1.315 / 1.509 | 0.998 / 1.166 | 1.148 / 1.321 |

The disposable SciPy 1.18.1 comparison used [Hermite](https://docs.scipy.org/doc/scipy/reference/generated/scipy.interpolate.CubicHermiteSpline.html) with adjacent one-sided differences, [PCHIP](https://docs.scipy.org/doc/scipy/reference/generated/scipy.interpolate.PchipInterpolator.html) and default [CubicSpline](https://docs.scipy.org/doc/scipy/reference/generated/scipy.interpolate.CubicSpline.html) on four knots. The cubic is a small exact polynomial interpolator, not a universal winner. At eight missing samples and 8 kHz its RMS error grew to 1.39 versus 0.836 for linear. The length cap bounds extrapolation of local shape; it is not a listening-quality threshold. No outside implementation or dependency was adopted.

`cargo test --release --locked -p chassis-dsp --test repair` checks the [reference values and failure boundaries](../../crates/chassis-dsp/tests/repair.rs), including the smooth and high-frequency comparisons, polynomial reproduction, hidden impulse, overshoot, isolation, heap activity and rejection after a finite first candidate. Workspace checks passed with 464 default and 488 all-feature tests, formatting, warning-denied Clippy and rustdoc, cargo-deny and cargo-machete.
