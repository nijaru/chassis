# Roadmap

Chassis should be useful for signal processing without a plug-in, component or engine. See the [architecture](architecture.md) for boundaries, the [workspace](../README.md#workspace) for available packages and [validation](design/validation.md) for measured results.

## Active milestone — capture during export

The [streamed export](design/validation.md#streamed-placed-sources) combines [finite echo preroll](design/validation.md#finite-echo-preroll), [held gain](design/validation.md#held-gain-on-seek) and [compressor replay](design/validation.md#compressor-before-automated-echoes). Preparing the saved detector currently repeats a full prefix pass. [Next](next-runtime-slice.md), capture one requested checkpoint during an ordinary export and verify that failed attempts cannot publish it.

### Foundation review

- **Standalone use:** [isolated Cargo projects](design/validation.md#isolated-core-consumers) exercise DSP and runtime independently. Keep them separate. Further kernel optimization needs a measured workload.
- **Application execution:** [aligned sources](design/composition.md#independent-source-tails) already cover trim, overlap and drain. The [export example](design/composition.md#metered-stereo-export) uses driver-provided valid spans for both metering and output. Keep selection and publication policy with the application; no new sink abstraction or graph is needed.
- **Deployment and presentation:** retain the format consumers and [independent presentation schedules](design/media-execution.md#independent-schedules) as regression checks. A display can skip observations; an export cannot skip samples. Neither a new adapter nor a live device is needed to test that distinction.
- **Release readiness:** the [core stability gates](design/sdk-baseline.md#core-stability-gates) still require explicit compatibility and platform decisions. Successful headless examples do not qualify live deadlines or host sessions.

## Mixed audio execution

Keep mixed execution [caller-owned](design/composition.md#caller-owned-mixed-path). The examples combine standalone compression with managed gain, [align a delayed branch](design/validation.md#delayed-mixed-path) and [route ordered steps](design/validation.md#ordered-mixed-steps) without widening the sealed stage interface. Require equivalent audio, timing, routing, failure and reclamation behavior before replacing specialized paths.

The [cost comparison](design/validation.md#mixed-execution-cost-isolation) did not justify a new router. The [shared gain](design/validation.md#shared-held-gain) evaluates a held coefficient once per block. This helped sparse and event-free f64 workloads but slowed dense automation. Keep that choice local to the processor.

## Standalone DSP foundations

The [EQ](design/validation.md#standalone-eq-baseline), [linked compressor](design/validation.md#standalone-linked-compressor-baseline) and [streaming analyzer](design/validation.md#standalone-spectral-baseline) now have reproducible standalone correctness, resource and timing checks on macOS arm64. EQ showed no consistent late-decay penalty. Compressor history matters even during silence. FFT work depends on completed windows, so keep streaming analysis independent of in-place transforms.

The [peak and RMS baseline](design/validation.md#sample-peak-and-rms-baseline) separates observation from reads. Rising maxima cost more than steady levels for RMS. Retain scaled, compensated accumulation. The [inter-sample peak baseline](design/validation.md#inter-sample-peak-baseline) found similar observation costs across block sizes and precisions. Finishing a short selection can cost more than observing it. The [production comparison](design/validation.md#production-inter-sample-peak-kernel) retained the padded coefficient row: about 57% lower observation time on the tested M3 Max with unchanged peak results.

The [planar stereo trial](design/validation.md#planar-stereo-chain) retained ordinary slices. The [dual-precision insert](design/validation.md#dual-precision-embedded-compressor) handles f32 and f64 through one detector and rounds only the completed mix. Neither required a new buffer abstraction. The [threshold edit](design/validation.md#compressor-threshold-edits) changes the next target without resetting release. Use the [qualification policy](design/validation.md#standalone-dsp-qualification) for further interface changes.

## Shared core stability

Test default time, DSP and runtime independently of optional features. The [isolated consumer checks](design/validation.md#isolated-core-consumers) now exercise a stateful compressor edit with only the DSP package and gain recall with only the runtime. Keep the [unchanged consumer and saved-state check](design/validation.md#sdk-upgrade-rehearsal) as a regression witness. Review intentional breaks explicitly against the [core stability gates](design/sdk-baseline.md#core-stability-gates); do not move the baseline to hide a regression. Reproduce shared defects without a host.

## Plug-in deployment

The [external walkthrough gate](design/validation.md#external-walkthrough-gate) checks the actual copyable stereo gain, including the [subnormal regression](design/validation.md#walkthrough-output-boundary) that standard validation missed.

Maintain CLAP and the [two isolated native VST3 exports](design/validation.md#two-vst3-exports) as regression consumers while adapter expansion is paused. Resume VST3 work with [declaration admission](research/vst3-deployment.md) before broadening export support. Qualify format conformance, editor integration and named hosts separately. The [REAPER smoke](design/validation.md#reaper-786-candidate-refresh) applies only to its CLAP candidate.

## Later decisions

After foundation changes, recheck direct embedding, authoring cost, state interchange and both format consumers. Review independent adoption, compatibility, distribution and licensing before proposing a release.

Device streaming, third-party hosting and editor toolkits need concrete consumers. Keep application documents, scheduling policy and mixing decisions with applications. Use [independent media schedules](design/media-execution.md#independent-schedules) to test shared timing requirements before introducing graphics or a common media executor.
