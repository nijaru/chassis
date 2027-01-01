# Roadmap

Chassis should let a Rust developer use a numerical kernel directly, embed it in a larger application or deploy it as a plug-in. A caller should pay for the layers it uses. The [architecture](architecture.md) defines those boundaries; the [SDK baseline](design/sdk-baseline.md) and [validation record](design/validation.md) distinguish implemented behavior from compatibility and support commitments.

## Active milestone — map modulation to a control range

A [triangle sweep](design/phase.md#triangle-sweeps) or sine produces values from −1 to 1. A caller may want a narrower pan, an inverted sweep or a gain that never reaches silence. [Next task](next-runtime-slice.md): map a bipolar value to caller-selected endpoints independently of the waveform.

## Completed — sweep a control at constant speed

[Triangle sweeps](design/phase.md#triangle-sweeps) share the sine readout’s zero crossings and peaks. [Checks](design/validation.md#triangle-sweeps) cover slope, one-tick offsets and a repeating pan across pauses and reversals.

## Completed — read sine and cosine from periodic phase

[Quadrature readout](design/phase.md#quadrature-readout) preserves one-tick offsets near each axis. [Checks](design/validation.md#quadrature-readout) cover phase symmetry, energy and linked modulation across rate changes.

## Completed — track phase for periodic modulation

[Periodic phase](design/phase.md) supports signed rate changes and constant-time skips. [Checks](design/validation.md#periodic-phase) cover long runs, tiny steps, reverse wrap and a linked stereo pan.

## Completed — add a mono source to a stereo bus

[Mono sends](design/stereo.md#mono-sends) add one source to both channels without clearing previous contributions. [Checks](design/validation.md#mono-sends) cover moving pan, center energy, multiple sources and transactional length errors.

## Completed — transform stereo channels in place

[Fixed stereo matrices](design/stereo.md#fixed-stereo-matrices) compute both outputs from each original frame. [Checks](design/validation.md#fixed-stereo-matrices) cover width, channel order, independent planar references and row peaks.

## Completed — mix aligned audio blocks

[Audio block mixing](design/gain.md#audio-block-mixing) accepts fixed or per-frame linear gains. [Checks](design/validation.md#audio-block-mixing) cover linked transitions, endpoint selection, headroom and unchanged output on length errors.

## Completed — mix fixed parallel FIR paths

[Parallel FIR mixes](design/fir.md#fixed-parallel-mixes) preserve the caller’s path timing. [Checks](design/validation.md#fixed-parallel-mixes) cover dry and delayed inputs, complete drains, complex sums, cancellation and sample peaks.

## Completed — combine fixed FIR stages in series

[Fixed FIR cascades](design/fir.md#fixed-fir-cascades) combine two responses in caller storage. [Checks](design/validation.md#fixed-fir-cascades) compare complete serial drains, complex response products and attainable peak gain.

## Completed — reduce fractional-delay passband loss

[Four-tap Lagrange design](design/fir.md#four-tap-lagrange-delay) reduces quarter-rate loss at a 1.5-sample delay. [Checks](design/validation.md#four-tap-lagrange-delay) quantify the resulting overshoot and delay variation.

## Completed — read a fractional delay tap

[Linear fractional taps](design/delay.md#linear-fractional-taps) share one history with integer reads. [Checks](design/validation.md#linear-fractional-delay-taps) compare direct FIRs, timing and magnitude through the Nyquist null.

## Completed — crossfade two aligned signals

[Crossfade gains](design/gain.md#crossfade-gains) provide linear and equal-power pairs without controlling source timing. [Checks](design/validation.md#crossfade-gains) cover midpoint energy and peaks, endpoint precision and linked stereo transitions.

## Completed — reach a live target on an exact frame

[Live linear ramps](design/gain.md#live-linear-ramps) support interrupted transitions and constant-work skips. [Checks](design/validation.md#live-linear-ramps) cover linked stereo silence, direct skips and extreme durations.

## Completed — smooth changing control targets

[Live control smoothing](design/gain.md#live-control-smoothing) shares the compressor’s time-constant calculation without imposing its gain policy. [Checks](design/validation.md#live-control-smoothing) cover interrupted stereo gain, exponential timing and numerical limits.

## Completed — start a high-pass on a known constant input

[Constant input priming](design/equalization.md#constant-input-priming) avoids a false step without rendering a warmup. [Checks](design/validation.md#high-pass-constant-input-priming) compare detector gain and offset-free processing.

## Completed — inspect a prepared high-pass filter

[High-pass response](design/equalization.md#high-pass-response) evaluates the stored coefficients without advancing history. [Checks](design/validation.md#prepared-high-pass-response) distinguish pole rounding from query error near both frequency limits.

## Completed — reject DC in a continuous stream

The [first-order high-pass](design/equalization.md#first-order-high-pass) processes samples or blocks with continuous history. [Checks](design/validation.md#first-order-high-pass) cover geometric decay, biased tones, capture length and partition invariance.

## Completed — separate DC offset from varying signal level

[Mean and centered RMS](design/measurement.md#mean-and-centered-rms) measure signed offset and population deviation in one pass. [Checks](design/validation.md#mean-and-centered-rms) resolve adjacent sample values and compare against a two-pass reference.

## Completed — process stereo as mid and side

[Mid/side transforms](design/stereo.md) operate on frames and in-place planar blocks. [Checks](design/validation.md#mid-side-stereo) cover mono levels, energy scaling, reconstruction and numerical limits.

## Completed — search correlation over a bounded integer lag

[Bounded lag search](design/measurement.md#bounded-lag-search) reports signed lag, overlap, correlation and the strongest competing magnitude. [Independent rankings](design/validation.md#bounded-lag-search) agreed in 6,144 cases.

## Completed — measure correlation between aligned streams

[Zero-lag correlation](design/measurement.md#zero-lag-correlation) distinguishes reinforcement, inversion and orthogonality without mean removal. [Checks](design/validation.md#zero-lag-correlation) cover extreme levels, partition invariance and rejected blocks.

## Completed — combine fixed band gains into one response

[Fixed mixes](design/fir.md#fixed-band-mixes) replace an odd symmetric response in place for direct filtering and analysis. [Checks](design/validation.md#fixed-fir-band-mixes) compare weighted split renders, complex responses and attainable peaks.

## Completed — quantify FIR sample headroom

[Sample peak gain](design/fir.md#sample-peak-gain) works on direct and complementary coefficient slices. [Sign-matched inputs](design/validation.md#fir-sample-peak-gain) attain the predicted peaks without assuming the two bands peak together.

## Completed — test independent FIR accumulators

[Four adjacent outputs](design/fir.md#cost-and-limits) preserve tap order and require no extra caller storage. [Paired measurements](design/validation.md#adjacent-fir-outputs) supported keeping the grouped block path and scalar handling for short splits.

## Completed — measure direct FIR processing costs

The [FIR benchmark](../crates/chassis-dsp/benches/fir.rs) verifies 24 cases in CI without timing thresholds. [Measurements](design/validation.md#direct-fir-processing-cost) separate prepared filtering from setup and caller copies.

## Completed — prime directly into a finite drain

[Trailing silence](design/delay.md#priming) restores a partially drained history without a second buffer. [Checks](design/validation.md#priming-with-trailing-silence) cover explicit zero inputs, extreme counts and source-aligned previews.

## Completed — render a source-aligned FIR selection

The [standalone example](../crates/chassis-dsp/examples/fir_preview.rs) reads bounded context on both sides of a selection. [Crop checks](design/validation.md#source-aligned-fir-previews) cover both bands, including sources shorter than the filter delay.

## Completed — prime finite history for a preview

[Delay lines](design/delay.md#priming) and [FIRs](design/fir.md#priming-a-preview) replace history without replaying discarded output. [Checks](design/validation.md#finite-history-priming) cover tap order and bitwise agreement through drain.

## Completed — split a signal into complementary bands

[Complementary bands](design/fir.md#complementary-bands) use one convolution and the FIR’s own history. [Checks](design/validation.md#complementary-fir-bands) compare each band with independent convolution and their sum with the delayed input.

## Completed — design a linear-phase low-pass FIR

[Blackman low-pass design](design/fir.md#blackman-low-pass) writes symmetric, DC-normalized coefficients and returns a whole-frame alignment delay. [Checks](design/validation.md#blackman-low-pass) cover cutoff extremes, transition width, group delay and dry-path alignment.

## Completed — apply a short impulse response

[Direct FIR filtering](design/fir.md) applies borrowed or owned coefficients to an independent stream. [Checks](design/validation.md#direct-fir-filtering) cover full convolution, drain, measured complex response and partition equivalence.

## Completed — delay samples without a component

[DelayLine](design/delay.md) provides fixed delay and read-only taps for individual samples or whole frames. [Checks](design/validation.md#integer-sample-delay) cover history, reset, drain and the stereo example’s pure delay and optional echo.

## Completed — compare renders block by block

[Blockwise comparison](design/measurement.md#blockwise-comparison) retains the first peak index and RMS across aligned blocks. [Checks](design/validation.md#blockwise-comparison) cover arbitrary partitions, rejected blocks and delayed streaming against an offline reference.

## Completed — compare aligned renders without fitting gain

[Render difference](design/measurement.md#render-difference) reports peak, first peak index and RMS without adjusting either render. [Checks](design/validation.md#render-difference) distinguish a cold EQ preview from an exact replay.

## Completed — measure gain and residual across an aligned capture

[Constant-gain fitting](design/measurement.md#constant-gain-fit) estimates one signed multiplier and measures residual RMS directly. [Checks](design/validation.md#constant-gain-fit) cover delayed probes, weak orthogonal errors, silent frames and extreme scales.

## Completed — locate a probe in a delayed capture

[Whole-frame alignment](design/measurement.md#probe-alignment) reports the strongest normalized match, polarity and runner-up strength. [Checks](design/validation.md#probe-alignment) cover 4,096 exhaustive small cases, noise, ambiguous offsets and aligned audio gain.

## Completed — measure gain reduction from paired samples

[Signed reduction](design/measurement.md#gain-reduction-from-audio) recovers a gain trajectory from aligned nonzero audio. [Checks](design/validation.md#gain-reduction-from-audio) compare all 721 readings, first crossing and settling with the linked detector.

## Completed — measure settling in a finite capture

[Observed settling](design/measurement.md#observed-settling) finds the start of the final uninterrupted run within a target band. [Checks](design/validation.md#observed-settling) cover late excursions, minimum run lengths and analytical compressor responses.

## Completed — measure a gain-reduction step

[Step crossings](design/measurement.md#step-crossings) report the first observed boundary in either direction. [Checks](design/validation.md#step-crossings) compare captured attack and release against analytical timing and exercise nonmonotonic trajectories.

## Completed — edit compressor timing without resetting history

[Attack and release edits](design/dynamics.md#timing-changes) preserve the active envelope and static curve. [Checks](design/validation.md#compressor-timing-edits) cover analytical timing, rejected edits, reset and stereo partitioning.

## Completed — inspect the compressor’s static curve

[Static reduction](design/dynamics.md#static-curve) is available independently of smoothed reduction. [Checks](design/validation.md#compressor-static-curve) compare instantaneous audio, analytical curves and uninterrupted history.

## Completed — locate folded harmonics

[Harmonic placement](design/measurement.md#folded-harmonics) predicts the observed bin and first competing order. [Checks](design/validation.md#folded-harmonics) compare independent enumeration and cubic captures while keeping THD admission unchanged.

## Completed — identify two-tone intermodulation products

[Two-tone IM3](design/measurement.md#two-tone-products) checks for collisions through third order and measures both adjacent peaks. [Checks](design/validation.md#two-tone-products) compare signed product enumeration and independent cubic predictions.

## Completed — compare coherent input and output

[Paired captures](design/measurement.md#paired-captures) measure complex gain without requiring an absolute peak reading. [Checks](design/validation.md#paired-captures) compare phase, delay and settled EQ response across levels.

## Completed — isolate a component in a coherent capture

[Single-bin measurement](design/measurement.md#single-bin-measurement) returns a calibrated complex coefficient without requiring a fundamental. [Checks](design/validation.md#single-bin-measurement) separate a fourth harmonic from a louder unrelated tone and cover weak adjacent bins.

## Completed — evaluate linear automation from authored endpoints

[Authored ramps](design/composition.md#authored-linear-ramps) project directly from source points while keeping custom evaluators available. [Checks](design/validation.md#authored-linear-ramps) distinguish source rounding from exact replay.

## Completed — measure the residual after a coherent tone

[Full-band THD+N](design/measurement.md#full-band-residual) measures the residual after subtracting DC and the fundamental. [Checks](design/validation.md#coherent-residual) distinguish unrelated tones from selected harmonics and recover weak residuals lost by power subtraction.

## Completed — measure harmonic distortion in a coherent capture

[Harmonic analysis](design/measurement.md#harmonic-distortion) reports fundamental peak and THD through a chosen order. [Checks](design/validation.md#coherent-harmonic-distortion) cover polynomial distortion, unrelated bins, weak harmonics and settled EQ gain.

## Completed — generate coherent test tones

[Coherent tones](design/measurement.md#coherent-test-tones) fill arbitrary blocks from an absolute start. [Checks](design/validation.md#coherent-test-tones) cover phase, level, leakage, repeated captures and settled EQ gain.

## Completed — measure group delay from an impulse

[Group delay](design/measurement.md#group-delay) gives the negative phase derivative in samples without unwrapping. [Checks](design/validation.md#impulse-group-delay) cover phase wraps, fractional and negative delay, extreme levels, notches and truncated tails.

## Completed — measure frequency response from an impulse

[Finite capture analysis](design/measurement.md#frequency-response) measures magnitude and phase off the FFT grid. [Checks](design/validation.md#finite-impulse-response-measurement) compare captured EQ output with two analytical references and demonstrate truncation error.

## Completed — deliver a projected ramp as a slice

[Projected ramps](design/composition.md#projected-ramp-events) expose the remaining events as a slice or by-value iterator. [Checks](design/validation.md#projected-ramp-events) cover clipped endpoints, partial consumption and replay.

## Completed — size float automation scratch before rendering

[Float step capacity](design/composition.md#float-step-capacity) bounds scratch over arbitrary block alignments. [Exhaustive checks](design/validation.md#float-step-capacity) include ties and empty windows.

## Completed — process linked stereo slices directly

The [planar compressor](design/dynamics.md#planar-stereo) processes two slices without packing. [Checks](design/validation.md#planar-compressor-blocks) cover retryable length rejection and checkpoint replay.

## Completed — edit compressor ratio during release

[Ratio edits](design/dynamics.md#ratio-changes) preserve reduction. [Release checks](design/validation.md#compressor-ratio-edits) follow a loud key through 1:1 and back into compression.

## Completed — convert amplitude and decibels

[Standalone conversions](design/gain.md#amplitude-conversions) serve the envelope, compressor and EQ response example. [Checks](design/validation.md#amplitude-conversions) cover silence, numerical limits and unchanged compressor release.

## Completed — inspect a prepared EQ band

[PeakingEq::response](design/equalization.md#frequency-response) evaluates the prepared coefficients without advancing history. [Checks](design/validation.md#prepared-eq-response) distinguish evaluation accuracy from coefficient rounding near DC and Nyquist.

## Completed — spectral reconstruction into caller storage

[Slice output](design/spectral.md#slice-output) rejects short destinations before editing or advancing history. [Corrected retries](design/validation.md#spectral-slice-output) matched callback synthesis.

## Completed — spectral visitor capacity

[Analyzer visit counts](design/spectral.md#visitor-capacity) let a bounded feature writer check capacity before consuming input. [Retry checks](design/validation.md#spectral-visitor-capacity) preserve partial hops without replay.

## Completed — bounded spectral previews

[`Transform::preview`](design/spectral.md#bounded-previews) returns the required input, first frame number and local crop for a frame-local edit. [Checks](design/validation.md#spectral-preview-planning) cover full-render equivalence and clock limits.

## Completed — fallible spectral analysis

[Fallible visitors](design/spectral.md#fallible-analysis) stop mono or serial multichannel analysis at the first error. [Bounded feature storage checks](design/validation.md#fallible-spectral-analysis) cover finalization, reuse and isolation of the other channel.

## Completed — wildcard note targeting

[`NoteAddress::covers`](design/events-transport.md#semantic-note-events) distinguishes a broad target from a specific voice. [Retrigger checks](design/validation.md#wildcard-note-targeting) cover both directions and the packaged instrument.

## Completed — semantic note port edits

[`NoteEvent::with_port`](design/events-transport.md#semantic-note-events) changes only the port. [Routing and output checks](design/validation.md#semantic-note-port-edits) distinguish forwarded notes from voice completion on the original input.

## Completed — automation alongside routed notes

[`RoutedInstance`](design/composition.md#control-note-and-sidechain-routes) now accepts the caller’s block context. [Direct comparisons](design/validation.md#automation-alongside-routed-notes) cover destination-local controls and MIDI, source order, withholding and retry.

## Completed — bounded step projection

[FloatSteps](design/composition.md#block-delivery) projects ordered sets into caller storage without consuming points. The [two migrated callers](design/validation.md#bounded-float-step-projection) share capacity and offset checks while retaining separate seek and coalescing policies.

## Completed — CLAP audio port declarations

[Host-free audio validation](design/authoring-api.md#effect-conventions-belong-above-neutral-core) reports the offending key and a main-only mapping hint before packaging. The [walkthrough and upgrade checks](design/validation.md#clap-audio-port-preflight) retain the sidechain default and explicit host IDs.

## Completed — external compressor detection

A [mono or linked stereo key](design/dynamics.md#external-detection) can drive a single gain multiplier for any number of program channels. The [isolated DSP example](design/validation.md#external-compressor-detection) ducks stereo audio without runtime routing.

## Completed — fallible spectral output

[`Transform::try_push` and `try_finish`](design/spectral.md#fallible-output) stop on the first sink error and reset the stream for reuse. [Checks](design/validation.md#fallible-spectral-output) cover partial endings, final overlap and unchanged successful output across partitions.

## Completed — CLAP failure recovery

The [adapter](design/runtime.md#clap-terminal-failure) can ask the host once per instance to rebuild a failed activation. Rejected input remains retryable. [Headless checks](design/validation.md#clap-terminal-failure) cover ignored requests, recurring failures and explicit reactivation; host cooperation is not guaranteed.

## Completed — observable dynamics

[Current gain reduction](design/dynamics.md#gain-reduction) is available directly from the standalone compressor. The [isolated consumer](design/validation.md#compressor-gain-reduction) follows release through silence without inferring it from audio. Display smoothing, peak hold and cross-thread delivery remain caller decisions.

## Why the priority changed

The [foundation review](design/validation.md#sdk-foundation-review) found that the last 23 commits through `5704ae1` improved consumer evidence without changing the library sources. That work answered a substantial question: a caller can [combine DSP and runtime outside the workspace](design/validation.md#independent-offline-application), reconstruct [stateful selections](design/validation.md#compressor-before-automated-echoes) and [stage output](design/validation.md#staged-file-export) without a Chassis project model. Keep those checks as regressions. Further variations need a new failure or a missing capability.

The [mixed-rate checks](design/validation.md#mixed-rate-clip-boundaries) establish frame ownership, not audio conversion. A converter comparison would answer a different question. Reopen it when a caller needs mixed-rate PCM and can specify quality, delay, memory and seek requirements. Compare existing libraries before owning an algorithm or adding a dependency.

## Architecture assessment

| Boundary | Evidence and decision |
| --- | --- |
| Standalone DSP and analysis | [EQ](design/equalization.md), [dynamics](design/dynamics.md), [meters](design/measurement.md) and optional [spectral processing](design/spectral.md) have distinct state and delivery rules. Keep direct slice and frame calls. A mandatory processor trait would make whole-program measurement and variable-output transforms imitate an insert. Require a concrete caller for new operations. |
| Runtime and composition | [Admission and failure](design/runtime.md#processing) distinguish retryable input from damaged DSP. [Prepared resources](design/runtime-services.md) have separate publication and reclamation rules. Keep one owner of active history. An export checkpoint of a known kernel does not justify serializing live components or moving timeline and file policy into the runtime. |
| Authoring | [Typed controls and stereo traversal](design/validation.md#linked-stereo-transform) reduce repeated validation and lane handling. Plain float sets now share window selection in the [embedded compressor](../crates/chassis-runtime/examples/embedded_compressor.rs) and [export](../crates/chassis-runtime/examples/support/source_tails.rs). The latter coalesces plain sets; the [mixed router](design/composition.md#ordered-mixed-steps) preserves destination order. Share offset calculation only where ordering, overflow and retry semantics agree. |
| Realtime and performance | Heap probes and [useful-DSP benchmarks](design/validation.md#realtime-allocation-and-performance) cover specific workloads. They do not establish worst-case deadlines. The [layout trial](design/validation.md#planar-stereo-chain) and [routing measurements](design/validation.md#mixed-execution-cost-isolation) do not justify a new buffer model or scheduler. Profile a failing workload before changing either. |
| Media and devices | [Independent schedules](design/media-execution.md#independent-schedules) demonstrate why skipping a display update must not skip audio. Keep time conversion independent of transport and device clocks. These simulations do not qualify a live device, graphics backend or host. |

## Choosing subsequent work

Prioritize reusable DSP and engine operations that work without a format adapter. Keep [plug-in deployment](#plug-in-deployment) working as a consumer; expand it when a concrete export or host requirement justifies the work. Review the remaining gaps against real callers before choosing the next task. Prioritize reproduced defects, missing operations and measured consumer costs over more variations of existing examples. Keep the [foundation review](design/validation.md#sdk-foundation-review) as historical evidence.

## Shared core stability

Keep the [isolated consumers](design/validation.md#isolated-core-consumers), default and optional feature checks, numerical references, partition equivalence and failure-path heap probes. Preserve [historical state fixtures](design/state-format.md) independently of Rust source compatibility. Before a stability claim, review the [core gates](design/sdk-baseline.md#core-stability-gates): supported platforms and features, resource budgets and overload behavior, state migrations, source compatibility and documented exclusions. A green workspace does not settle any release decision.

## Plug-in deployment

Maintain the [external CLAP walkthrough](design/validation.md#external-walkthrough-gate) and [two isolated native VST3 exports](design/validation.md#two-vst3-exports) as regression consumers. Keep the reviewed Clack revision. Resume VST3 expansion only with a distribution need and [declaration admission](research/vst3-deployment.md). Qualify format conformance, editor integration and named hosts separately. The [REAPER smoke](design/validation.md#reaper-786-candidate-refresh) applies to its CLAP candidate only.
