# Short-time spectral analysis and reconstruction

Enable `chassis-dsp/spectral` for portable transforms or `spectral-simd` to request [native planner optimizations](../dependencies.md#optional-spectral-backend). The [analysis and synthesis APIs](../../crates/chassis-dsp/src/spectral.rs) share the same framing for finite `f64` PCM. Applications own sample rate, stream origins, selections, channel aggregation, band boundaries, masks and file I/O.

- Use `Analyzer` for one channel. For parallel analysis, `left.new_stream()` shares the immutable plan and window but allocates its own bins, scratch and empty history.
- Use `ChannelAnalyzer::new(size, channels)` to process channels in turn. Each has independent input history, but all borrow the same bins and FFT scratch during each call. Pass a zero-based index to `push`, `finish` and `reset`. Finish each channel separately. Unequal read sizes and out-of-order channel visits are valid; indices outside the configured range panic.
- Use `Transform` per channel to edit complex bins and synthesize audio.

## Finite selections

Choose a power-of-two length `N` from 2 through 65,536 and let `H = N/2`. Frame `j` starts at `jH − H` relative to the first supplied sample. Use zero outside the supplied interval. For `L > 0` there are `ceil(L/H) + 1` frames; empty input emits none. The half-sample-shifted sine window is `w[i] = sin(π(i + 0.5)/N)` for `0 ≤ i < N`. Every source sample lies in two windows whose squared weights sum to one, including the first and last samples.

`push` accepts arbitrary partitions. Call `finish` with the same visitor or edit to include a partial hop and the final overlap. It then resets the plan. `reset` alone abandons pending work. A zero-padded selection is not a preview of a larger transform: cropping the latter requires the same frame grid and surrounding signal.

## Visitor capacity

Use [`Analyzer::visits(samples)` or `ChannelAnalyzer::visits(channel, samples)`](../../crates/chassis-dsp/src/spectral.rs) before handing input to a bounded destination. The returned `VisitCounts` has two fields: `push` counts windows completed by that many additional samples, and `finish` counts windows delivered if the caller immediately finishes afterward. Pass zero to check the current ending. These are visitor calls, not synthesized sample counts.

A partial hop needs two final visits, an exact nonempty ending needs one, and an empty stream needs none. The query uses the selected history in constant work and storage. It runs no FFT and changes no state. It returns `None` if the combined count cannot fit `usize` or the stream clock cannot advance through the final window. Counts assume every visit succeeds and no intervening change to the stream.

If one record per visit will not fit, split the input or free space before processing. [Retrying the query](validation.md#spectral-visitor-capacity) needs no replay. A visitor that actually returns an error ends the stream as described below.

## Fallible analysis

Use [`Analyzer::try_push(input, visit)` and `try_finish(visit)`](../../crates/chassis-dsp/src/spectral.rs) when the visitor returns `Result<(), E>`. For `ChannelAnalyzer`, pass the channel index first. For example, a feature writer can reject the first frame that does not fit its destination instead of computing the rest of the block. The ordinary `push` and `finish` calls use the same framing with an infallible visitor.

The first error stops analysis immediately and returns the visitor’s error. The analyzer clears that channel’s history in work proportional to the FFT size. The next input starts at sample zero. Successful finalization also resets that channel. [Other channels](validation.md#fallible-spectral-analysis) keep their histories, including pending partial hops. A failed call does not roll back visitor writes or supply a resume offset. To reproduce a selection, restore caller state and replay from the appropriate origin. Reset or discard the stream after an unwind.

For a live display that may skip updates, keep consuming audio and replace stale measurements as in [audio_visual](../../crates/chassis-dsp/examples/audio_visual.rs). Returning an error abandons the stream, not just one update.

## Slice output

Use [`Transform::push_into(input, edit, output)` and `finish_into(edit, output)`](../../crates/chassis-dsp/src/spectral.rs) for a known-size destination. Both return the number of mono samples written to the start of the slice and leave any suffix untouched. The [preview renderer](../../crates/chassis-dsp/examples/spectral_preview.rs) advances through one output buffer by those counts and keeps the crop in the same allocation.

Each new window completes the preceding hop. The first window of a fresh stream writes nothing. Later windows write a full hop during input, so a small input that completes a pending hop can produce more samples than it supplies. Finishing writes the previous unreturned hop and any partial input, then resets. A stream of nine samples at FFT size eight writes four samples during input and five at finish.

Both methods check the stream clock through finalization and the space needed for this call before any edits, writes or history changes. `OutputError::InsufficientSpace { required }` reports the full count for this call. Supply enough room and [retry the same call](validation.md#spectral-slice-output). `PositionOverflow` indicates a frame count or clock limit, not a storage shortage. Neither guarantee covers an edit panic or a callback sink that fails after processing begins.

## Fallible output

Use `Transform::try_push(input, edit, output)` and `try_finish(edit, output)` when the sink returns `Result<(), E>`. The edit remains infallible. Successful delivery has the same timing, hop sizes and samples as `push` and `finish`. Both interfaces use the same history and synthesis path.

The first sink error stops the operation. The transform performs no more edits or output calls, clears input history and overlap, and returns the original error. Clearing takes work proportional to the FFT size, not the remaining input length. The next stream starts at sample zero with the same setup and scratch. Successful finalization also resets the stream.

Input history has advanced before delivery. An edit may have mutated external state and a sink may have written part of the failed hop. There is no rollback or resume offset. Do not retry just the failed block. To reproduce the selection, restore caller state and replay from the appropriate origin into a clean destination. A panic is different from a returned error: reset or discard the transform after an unwind.

## Window positions

`Spectrum::timing()` and the first argument to each `Transform` edit expose the same `WindowTiming`. Use `WindowTiming::frame_index()` for the zero-based frame number on this stream’s grid, including the final padded frame. Do not count visitor calls. Each channel starts its own sample origin at zero after construction, reset or finish. The center advances by `H`; the signed logical window includes padding. The half-open input range excludes padding and may end before the final center. If `requires_finish()` is true, reaching that range's end alone is insufficient: the caller must signal EOF. A stream must fit the next hop position in `u64`. The slice methods check this before processing; unchecked callback delivery panics on clock overflow rather than wrapping.

See [media execution](media-execution.md) for how a presentation uses completed measurements without looking ahead.

## Energy and phase

`Spectrum::bins` exposes the unscaled negative-exponent DFT of windowed input in ascending order `k = 0..=H`. Phase is relative to the frame start, not the center. Bin centers are `k × sample_rate / N` Hz. `Spectrum::energies` returns `|X[k]|² / N` at DC and Nyquist and twice that for interior bins, accounting for negative frequencies. Sum over frames and the chosen bins, then divide by **original sample count** for band mean square. Across all bins this equals time-domain mean square. This is neither power per Hz nor a sinusoidal amplitude calibration. Use ordinary audio magnitudes with headroom for transforms and squaring.

## Synthesis and cost

`Transform` discards imaginary DC and Nyquist, mirrors the other bins by conjugation, divides the inverse by `N`, applies the same window and adds overlaps. It emits the preceding hop only when complete, cropping to exactly `L` samples. Without finalization the first output hop requires `N` input samples. Subsequent hops require `H` more. This is offline block delivery, not a component latency declaration.

Setup allocates plans, the window, input history, bins, FFT scratch and (for synthesis) one overlap. Forward and inverse reuse the same bins and scratch. Storage does not grow with selection duration. Callbacks borrow slices synchronously. Reset or discard the plan if a visitor unwinds. Neither callback deadlines nor realtime safety have been qualified. See [backend review](../dependencies.md#optional-spectral-backend).

### Independent streams versus serial workspace reuse

A release probe on macOS arm64 (Rust 1.100.1, RustFFT 6.4.1 with default features enabled by the caller) compared two analysis streams with a direct FFT implementation that processes channels in turn. All 3,240 per-channel and combined band readings matched exactly, including silent bands. At 48 kHz it used 257-frame reads, FFT sizes 64, 1,024, 4,096 and 65,536, lengths 1, H−1, H, H+1, N+17 and 3N+5, and two band layouts. Inputs covered silence, opposing edge impulses, DC and Nyquist, and unequal tones and sweeps.

At N = 65,536, two independently planned analyzers retained 8,388,512 requested heap bytes versus 6,815,696 with `new_stream`. Sharing eliminates duplicate immutable setup, not the second set of bins and scratch. For lockstep channels a caller reusing one workspace can still use less memory. These are allocator counts for that build, not resident memory, a throughput result or a bound for other FFT backends.

The serial API removes that second workspace. [Tests](../../crates/chassis-dsp/tests/spectral.rs) compare complex bins with independent mono analyses through partial input, channel reset and separate finishes, with no heap activity during processing. A second release probe using `spectral-simd` and 256-frame reads matched the same 3,240 readings exactly. At N = 65,536 the complete stereo measurement peaked at 4,990,296 requested heap bytes versus 5,252,352 for the direct implementation. This includes caller buffers and band mapping; it is not a measurement of workspace size alone.

## Bounded previews

Call [`Transform::preview(selection, source_len)`](../../crates/chassis-dsp/src/spectral.rs) with a half-open range of sample positions. Planning uses constant work and storage and neither reads nor changes pending samples. It returns `None` if the selection is reversed, extends beyond the source, or the local hop clock cannot advance past the last padded frame. Only the local stream needs to fit that clock, even near the end of a long source.

Start with a clean transform on the same grid. Feed the returned `input` range, use `first_frame + timing.frame_index()` for the original frame number, finish and keep `crop` from the reconstructed samples. Timing and padding still describe the local stream. Do not use its artificial edges as the original signal boundaries.

The [preview example](../../crates/chassis-dsp/examples/spectral_preview.rs) applies attenuation based on the original frame number. For a nonempty selection `[a,b)`, let `p = floor(a/H)` and `q = floor((b−1)/H)`. Output hop k combines frames k and k+1, which together read hops k−1 through k+1. The smallest whole-hop input covering all required windows is therefore:

```text
start = max(0, (p−1)H)
end   = min(source_length, (q+2)H)
```

The frame origin is `start/H` and the local crop is `[a−start,b−start)`. The artificial outer overlaps cannot affect that crop. Empty selections need no input. At most two additional hops beyond the intersected output hops are read, regardless of source duration. This only works for edits that depend on each frame and its absolute coordinates. A stateful edit or earlier IIR stage needs its own history or replay.

Run `cargo run --locked -p chassis-dsp --features spectral --example spectral_preview`. With H=32 the selection `[391,478)` needs only `[352,512)`. Five partitions match the full crop exactly. Omitting either neighboring transient, restarting frame numbering or transforming the isolated selection changes the result. Tests also compare every interval of short sources and verify constant span length after shifting the selection by up to one million hops. [Planner checks](validation.md#spectral-preview-planning) also cover the smallest FFT and the end of the sample clock.

## Evidence

`cargo test --release --locked -p chassis-dsp --features spectral --test spectral` runs the [numerical checks](../../crates/chassis-dsp/tests/spectral.rs). Independent [SciPy ShortTimeFFT](https://docs.scipy.org/doc/scipy/reference/generated/scipy.signal.ShortTimeFFT.html) 1.18.1 with the same sine window, `phase_shift=None`, `N=64` and `H=32` produced matching complex bin 3 across five frames of `cos(0.37 n)` for 97 samples (absolute tolerance `1e−12`). SciPy inversion at lengths 32, 33, 64 and 97 had maximum sample error below `5e−16`.

Rust checks include silence, DC, Nyquist, an off-bin tone, both endpoint impulses, empty and short signals, partial hops, arbitrary partitions, independent time-domain energy, and per-bin impulse energy. Complementary attenuation and removed audio recombine within `1e−12` per sample. These tolerances describe the fixtures, not all signals. The [streaming baseline](validation.md#standalone-spectral-baseline) measures full pushes by window count and finalization separately for both planner configurations.
