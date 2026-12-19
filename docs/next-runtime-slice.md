# Current task — mixed-rate source alignment

Evaluate the [active milestone](roadmap.md#active-milestone--mixed-rate-source-alignment) for a caller rendering 44.1 and 48 kHz PCM into one 48 kHz stream. The [alignment example](../crates/chassis-runtime/examples/aligned_inputs.rs) already covers sources at a common rate. Determine what additional reusable timing or conversion work is actually missing. Keep file decoding, clip placement, summing, selection and playback policy in applications.

## Establish a reference

Read [DSP and analysis](architecture.md#dsp-and-analysis), [composition](design/composition.md), [dependency policy](dependencies.md) and [licensing](licensing.md). Compare established rate conversion libraries and an independent reference. Do not write a general resampler or adopt a dependency merely to wrap it. Consider both distribution models, optionality, platform support and offline resource costs.

## Verify alignment

- Define the source-to-output time origin, output frame count and rounding, backend delay compensation, end padding and cropping. Keep conversion delay distinct from downstream processor latency. Do not infer variable-speed or time-stretch support.
- Check known impulses at shared physical times and off-grid positions, passband tones, silence, empty and short sources, uneven partitions and final partial blocks. Compare an overlap preview to a full-render crop with equivalent history. Include a negative control for uncorrected timing.
- If existing libraries and caller scheduling suffice, document the direct path and evidence. Only implement SDK code if a reusable contract is missing. Do not introduce a project timeline, graph, device backend or realtime claim.

Record the decision and checks in the owning design document, then advance the roadmap and this file.
