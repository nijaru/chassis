# Periodic phase

Use [`phase::Phase` and `phase::Step`](../../crates/chassis-dsp/src/phase.rs) for a periodic signal whose rate can change while it runs. A phase stores a position, not a rate. Prepare a step once for a fixed rate. Pass a different step to the next advance to change speed or direction without resetting the cycle.

## Frame order

For a 2 Hz control updated at 48 kHz, start with `Phase::new(0.)?` and `Step::new(2. / 48_000.)?`. Use the actual control update rate if it differs from the audio sample rate.

1. Read `phase.turns()` or `phase.sin_cos()` for the current frame.
2. Map the phase to a control and share it across linked channels. For example, a [mono send](stereo.md#mono-sends) can pan using `0.5 + 0.5 * phase.sin_cos().0` as the [crossfade position](gain.md#crossfade-gains).
3. Call `phase.advance(step)` once. Keep the position across blocks.

Advancing before reading skips the initial position. To skip n updates at one rate, use `advance_by(step, n)`. It gives the same stored phase as n individual advances, even for `u64::MAX`. Split skips at rate changes. All operations take constant work without allocation.

## Quadrature readout

Call `let (sine, cosine) = phase.sin_cos();` for two unit-amplitude signals a quarter turn apart. At positions 0, 0.25, 0.5 and 0.75 turns the pairs are exactly (0, 1), (1, 0), (0, −1) and (−1, 0), ignoring the sign of zero. With a positive step, sine rises from zero and cosine starts at its positive peak. A negative step runs through the same positions in reverse. Read both values before advancing once.

The calculation selects the nearest axis in integer ticks. Only the signed offset, at most one eighth of a turn in magnitude, is converted to f64 and then to radians. One sine/cosine evaluation followed by swaps and sign changes gives the pair. One tick past a quarter turn, `turns()` still reads 0.25 but cosine is about −3.41 × 10⁻¹⁹. The Fourier routines also reduce around axes, but their inputs are already floating-point turns. Converting the stored position first would lose this offset.

The readout neither changes the stored position nor corrects [rate quantization](#range-and-precision). Away from the axes both components can round, so their squared sum need not equal one exactly. Amplitude, modulation depth and rate changes belong to the caller. See [quadrature checks](validation.md#quadrature-readout).

## Triangle sweeps

Read `phase.triangle()` for a constant-speed sweep between −1 and 1. The triangle follows the same zero crossings and peaks as sine: at successive quarter turns starting at zero it reads 0, 1, 0, −1, then 0 at wrap. Its slope is +4 per turn around wrap and −4 around half a turn. On a single slope, each advance changes the value by the slope times the signed step, up to rounding. A step across a peak can cover parts of both slopes.

For a repeating [pan](stereo.md#mono-sends), start at 0.75 turns and pass `0.5 + 0.5 * phase.triangle()` to `Crossfade::Linear.gains`. At 1/64 turn per frame this starts hard left, reaches hard right after 32 advances and returns after 64. Read once per frame, then advance. A zero step holds the current position. Negating the step reverses the motion without resetting phase.

The calculation folds the stored ticks around the zero crossings before converting to f64. A one-tick offset from a crossing gives a magnitude of 2⁻⁶². Near an extremum distinct positions can round to the same peak. Mapping to a unipolar range can also round small deviations from center away. The triangle is not band-limited: its corners produce harmonics that can alias even when the fundamental is below Nyquist. See [triangle checks](validation.md#triangle-sweeps).

## Range and precision

One turn is 2⁶⁴ ticks. Construction and reset discard whole turns from any finite phase and round the signed fraction to the nearest tick, with ties away from zero. A non-finite reset fails without changing the position. Negative phases wrap: −0.125 starts at 0.875. A large f64 input may already have lost its fractional part.

A step accepts finite rates from −0.5 through 0.5 cycles per frame. Zero holds, negative runs backwards and the two half-turn steps are equivalent modulo one turn. Rates use the same rounding as positions, but a nonzero magnitude below 2⁻⁶⁵ returns `PhaseError::RateTooSmall` instead of silently stopping. A failed step construction cannot affect a running phase.

Integer addition wraps exactly. Relative to the supplied rate, quantization contributes at most 2⁻⁶⁵ turns of error per frame. The f64 readout stays in [0, 1): values rounding to one return the largest f64 below one. Distinct positions can read alike. Keep the accumulator rather than rebuilding it from each reading. Compare phases by circular distance near wrap.

Use a [coherent test tone](measurement.md#coherent-test-tones) instead for a measurement capture specified by integer cycle and frame counts. Its indexed phase repeats at the capture boundary without quantizing a per-frame rate. See [phase checks](validation.md#periodic-phase).
