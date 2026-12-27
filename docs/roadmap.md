# Roadmap

Chassis should be useful for signal processing without a plug-in, component or engine. See the [architecture](architecture.md) for boundaries, the [workspace](../README.md#workspace) for available packages and [validation](design/validation.md) for measured results.

## Active milestone — standalone DSP consumption

The runtime and plug-in examples have external build checks. [Next](next-runtime-slice.md), verify that an application can depend on the standalone DSP package alone and process a stateful edit without importing runtime or deployment dependencies.

## Mixed audio execution

The [first trial](design/validation.md#mixed-stereo-path) combined standalone compression and managed gain with one stereo scratch buffer and no new stage interface. The [delayed mix](design/validation.md#delayed-mixed-path) reused stereo compensation and the same commit rule. [Ordered steps](design/validation.md#ordered-mixed-steps) preserved source timing without splitting caller blocks. The [mixed baseline](design/validation.md#mixed-execution-baseline) found a repeatable small-block cost even without edits. [Matched variants](design/validation.md#mixed-execution-cost-isolation) placed most of the difference in the managed stage comparison, not the router. The [held-gain trial](design/validation.md#held-gain-trial) improved mostly constant blocks but slowed dense automation. The [shared walkthrough](design/validation.md#shared-held-gain) retained the improvement in f64 measurements and passed both precision checks. Keep the mixed path caller-owned. Require equivalent audio, timing, routing, failure and reclamation behavior before replacing specialized paths. A general graph or scheduler is not a prerequisite.

## Standalone DSP foundations

The [EQ](design/validation.md#standalone-eq-baseline), [linked compressor](design/validation.md#standalone-linked-compressor-baseline) and [streaming analyzer](design/validation.md#standalone-spectral-baseline) now have reproducible standalone correctness, resource and timing checks on macOS arm64. EQ showed no consistent late-decay penalty. Compressor history matters even during silence. FFT work depends on completed windows, so keep streaming analysis independent of in-place transforms.

The [planar stereo trial](design/validation.md#planar-stereo-chain) retained ordinary slices. The [dual-precision insert](design/validation.md#dual-precision-embedded-compressor) handles f32 and f64 through one detector and rounds only the completed mix. Neither required a new buffer abstraction. The [threshold edit](design/validation.md#compressor-threshold-edits) changes the next target without resetting release. Use the [qualification policy](design/validation.md#standalone-dsp-qualification) for further interface changes.

## Shared core stability

Test default time, DSP and runtime independently of optional features. Keep the [unchanged consumer and saved-state check](design/validation.md#sdk-upgrade-rehearsal) as a regression witness. Review intentional breaks explicitly against the [core stability gates](design/sdk-baseline.md#core-stability-gates); do not move the baseline to hide a regression. Reproduce shared defects without a host.

## Plug-in deployment

The [external walkthrough gate](design/validation.md#external-walkthrough-gate) checks the actual copyable stereo gain, including the [subnormal regression](design/validation.md#walkthrough-output-boundary) that standard validation missed.

Maintain CLAP and the [two isolated native VST3 exports](design/validation.md#two-vst3-exports) as regression consumers while adapter expansion is paused. Resume VST3 work with [declaration admission](research/vst3-deployment.md) before broadening export support. Qualify format conformance, editor integration and named hosts separately. The [REAPER smoke](design/validation.md#reaper-786-candidate-refresh) applies only to its CLAP candidate.

## Later decisions

After foundation changes, recheck direct embedding, authoring cost, state interchange and both format consumers. Review independent adoption, compatibility, distribution and licensing before proposing a release.

Device streaming, third-party hosting and editor toolkits need concrete consumers. Keep application documents, scheduling policy and mixing decisions with applications. Use [independent media schedules](design/media-execution.md#independent-schedules) to test shared timing requirements before introducing graphics or a common media executor.
