# Sample-positioned gain

[`GainEnvelope`](../../crates/chassis-dsp/src/gain.rs) converts a borrowed series of frame positions and dB offsets into linear amplitude. It needs no sample rate, component or runtime. Use `GainPoint` directly or implement `From<LocalPoint> for GainPoint` for a copyable point type. Conversion must be deterministic and allocation-free. The cursor retains the slice, not a second point array.

## Amplitude conversions

Use [`gain::db_to_amplitude(db)` and `gain::amplitude_to_db(ratio)`](../../crates/chassis-dsp/src/gain.rs) without constructing an envelope. These functions use `10^(db / 20)` and `20 log10(ratio)`. Unity is 0 dB and a factor of two is about +6.02 dB. Supply a nonnegative magnitude ratio, not a power ratio. For signed PCM take the absolute value and divide by the chosen reference amplitude first.

Either signed zero maps to −∞ dB. Negative ratios, including −∞, give NaN. From dB, −∞ maps to zero. Both conversions propagate NaN and +∞. [Extreme finite levels](validation.md#amplitude-conversions) can produce subnormal, zero or infinite amplitudes. Do not rely on exact round trips. Callers choose display floors and validation rules. The envelope below still rejects zero and nonfinite multipliers.

For [reduction from aligned audio](measurement.md#gain-reduction-from-audio), use `gain::reduction_db(input, output)` instead of forming a ratio first. The sign convention is reversed from a gain in dB: halving the magnitude gives about **+6.02 dB of reduction**. Within a factor of two the operation uses `ln_1p` of the magnitude difference divided by the smaller magnitude. Otherwise it subtracts the two dB levels. This preserves small relative changes and avoids overflowing or underflowing an intermediate ratio. See [numerical checks](validation.md#gain-reduction-from-audio).

For a [constant-gain fit](measurement.md#constant-gain-fit), `gain::fit(input, output)` returns a signed linear multiplier and the RMS error across aligned frames. Unlike `reduction_db`, its sign describes polarity, not attenuation.

## Live control smoothing

Use [`smooth::OnePole::new(sample_rate, time_ms, initial)`](../../crates/chassis-dsp/src/smooth.rs) when a scalar target can change before the previous transition ends. Supply the current control value as `initial` to avoid a startup transition. Call `advance(target)` once per frame, including while a target holds. It returns the updated value for that frame. For linked stereo gain, multiply both samples by the same result. Advancing per channel would make the transition twice as fast and give the channels different gains.

For positive time T in milliseconds and sample rate R in Hz, the fraction of the remaining gap applied per frame is `a = −expm1(−1000 / (T R))`. Each step moves from y to y + a (target − y). After one time constant the control has covered about 63.2% of the distance to a fixed target. Zero milliseconds selects the target immediately. A new target takes effect on the next call from the current value. `value()` reads without advancing; `reset(value)` jumps to the supplied value without changing timing.

The caller chooses units. Smoothing a linear amplitude toward zero differs from smoothing a finite dB value and then [converting to amplitude](#amplitude-conversions). The smoother does not snap to silence or guarantee arrival on a particular frame. Keep [authored envelopes](#signal-and-coordinates) and explicit automation ramps unsmoothed when their timing must be preserved.

Rates from 1,000 through 768,000 Hz and times from 0 through 60,000 ms use the same step calculation as [compressor timing](dynamics.md#signal-path). Invalid settings and non-finite control values are rejected. A failed update or reset preserves the value. Setup computes the coefficient once. Each update uses fixed arithmetic without allocation, interpolating from the nearer endpoint or weighting opposite extremes separately if their difference overflows. Very short times can round to an immediate step. Small updates can round away or enter the subnormal range. See [timing and stereo checks](validation.md#live-control-smoothing).

## Live linear ramps

Use [`smooth::LinearRamp::new(initial)`](../../crates/chassis-dsp/src/smooth.rs) when a live control must finish on a specific frame. Call `set_target(target, frames)` once per edit, **not** once per block. It replaces any pending transition from the current value. Reissuing it restarts the countdown. Non-finite initial values and targets are rejected; failed edits leave the pending ramp intact.

For N > 0, the current value A is the starting boundary. The kth `advance()` returns A + (B − A) k/N in exact arithmetic for 1 ≤ k ≤ N. The Nth call returns the supplied target B directly and later calls hold it. A four-frame linear gain fade from unity to silence gives 0.75, 0.5, 0.25, 0. One frame waits for the next update; zero frames changes the value immediately. Apply one result per frame to all linked channels.

`value()` reads without advancing. `advance_by(k)` skips directly to the value after k updates, stopping at the target. It does not process audio or advance any other history. Use `remaining()` to decide when a transition has completed, even if the target equals the current value. The u64 countdown stays exact. Intermediate values can repeat or round to the target early. Each query uses the original endpoints and the integer distance to the nearer one, avoiding accumulated increments. Opposite extremes whose difference overflows use weighted terms. All operations take constant work and no allocation.

Unlike [one-pole smoothing](#live-control-smoothing), this transition has a fixed finish. Unlike a [runtime ramp](../../crates/chassis-runtime/src/render.rs) between inclusive authored positions, it needs no source coordinate or parameter index. To include both endpoints in N rendered samples for N ≥ 2, emit the initial value first, then advance N − 1 times. Units are caller-defined: zero linear amplitude is silence, zero dB is unity. See [live ramp checks](validation.md#live-linear-ramps).

## Crossfade gains

Call [`gain::Crossfade::Linear.gains(p)`](../../crates/chassis-dsp/src/gain.rs) or `Crossfade::EqualPower.gains(p)` for a position p in 0..=1. Both return `Some([outgoing, incoming])` in linear amplitude units, with exact endpoints [1, 0] and [0, 1]. Non-finite and out-of-range positions return `None`. Apply the pair as a x + b y to aligned sources x and y. The calculation allocates nothing.

| Law | Gains a, b | Midpoint | What stays constant in exact arithmetic |
| --- | --- | --- | --- |
| Linear | 1 − p, p | 0.5 each | a + b = 1 |
| EqualPower | cos(πp/2), sin(πp/2) | 1/√2 each | a² + b² = 1 |

For equal power the angle is measured from the nearer endpoint to preserve the quieter gain. Both midpoint gains use the same rounded constant so equal and opposite samples cancel. Drive the position with a [live linear ramp](#live-linear-ramps) or supply it directly. Advance once per frame and reuse the pair across linked channels. The caller keeps paths aligned and decides when to start, reverse or retire a path.

At a fixed position, for equal nonzero input RMS R and [correlation](measurement.md#zero-lag-correlation) ρ, output mean square is R²(a² + b² + 2abρ). Identical inputs retain their level with linear gains but rise by about 3.01 dB at the equal-power midpoint. Orthogonal inputs lose about 3.01 dB there with linear gains and retain their RMS with equal power. Inverted copies cancel at either midpoint. These are fixed-position results, not predictions of loudness over a moving fade.

Allow up to √2 times the larger input sample peak for equal power, even for orthogonal signals: individual samples can still reinforce. Linear mixing stays within the larger peak in exact arithmetic. Neither law clips or compensates latency. See [gain and energy checks](validation.md#crossfade-gains).

## Audio block mixing

Use [`gain::mix(&mut first, second, [a, b])`](../../crates/chassis-dsp/src/gain.rs) for fixed gains or `gain::mix_per_frame(&mut first, second, pairs)` for one pair per frame. Each call replaces the first mono block with a × first + b × second and leaves the second untouched. Both sources can be independent. The caller aligns their frames. For example, [1, 1] adds a track to an existing bus, [1, −1] subtracts it and [0.25, 0.75] gives a 75% linear wet mix when the first block is dry.

For a linked stereo transition, set a [ramp](#live-linear-ramps) target once. Fill a caller-owned slice of gain pairs for the current block, calling `Crossfade::Linear.gains(ramp.advance())` once per frame. Pass the same slice to both channel mixes. A four-update ramp from 0 to 1 gives incoming gains 0.25, 0.5, 0.75 and 1. Keep the ramp across blocks and reuse the storage. The [crossfade law](#crossfade-gains) determines the headroom needed.

Unequal audio lengths return `MixLengthMismatch::Audio`. Otherwise a short or long gain schedule returns `MixLengthMismatch::Gains`. A rejected call leaves its destination unchanged. Empty blocks with no scheduled pairs are valid. Validate all channel lengths before advancing a shared ramp if the whole transition must be all-or-nothing: a mix call cannot roll back the caller’s control or another channel.

Both operations make one pass without allocation. Supply finite samples and gains with headroom for each product and their sum. Ordinary f64 arithmetic applies even at zero gain: a muted NaN can propagate and the sign of zero can change. Nothing clips, normalizes or scans for invalid audio. In contrast, [parallel FIR mixing](fir.md#fixed-parallel-mixes) checks the computed coefficients before writing them and only applies to fixed filters on the same input. See [block mixing checks](validation.md#audio-block-mixing).

## Signal and coordinates

`new(trim_db, points)` rejects non-increasing positions and requires the trim alone and the trim plus each offset to convert to finite, strictly positive amplitudes. There is no implicit mute, clipping, smoothing or saturation of output samples. An empty series applies trim alone. A single point applies everywhere. Otherwise hold the nearest endpoint outside the series.

For frame `t` between points `a` and `b`, interpolate **in dB** and then convert once:

```text
db = a.db + (b.db - a.db) * (t - a.frame) / (b.frame - a.frame)
amplitude = 10 ^ ((trim_db + db) / 20)
```

`at(t)` uses the exact authored value at each anchor. Subtract `u64` positions before conversion so a short ramp retains its spacing even near the last representable frame. Distances beyond 2^53 can round in `f64`. Bound interpolation to the endpoint range to contain rounding near extreme levels. Use the same multiplier for all channels that should follow the same control.

Applications choose the coordinate origin, placement, fade endpoints and curve, channel policy and summing order. A preview supplies positions in the original envelope, not positions relative to the preview start. Seeking this curve does not restore EQ, compressor or other signal history. Component [parameter events](parameters-state.md) still have their own delivery and state contracts.

## Cost and checks

Construction validates in one pass. Sequential calls update a segment index in constant time and reuse the multiplier on holds. Crossing multiple points or returning to an earlier segment takes at most a binary search. Evaluation does not accumulate a slope or recursively multiply a step, so access order does not change the result.

[Tests](../../crates/chassis-dsp/tests/gain.rs) exercise rejected levels, duplicate and reversed frames, adjacent points, irregular partitions, late coordinates and out-of-order crops. A heap probe covers construction and evaluation. This is not callback deadline qualification. A release consumer comparison checked byte-identical stereo output for 0, 1, 4, 300, 3,000 and 30,000 points. Dense curves benefited most from removing per-frame searches; sparse timings varied.
