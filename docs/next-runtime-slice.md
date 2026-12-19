# Current task — integrated loudness

Evaluate [integrated loudness](roadmap.md#active-milestone--integrated-loudness) for a completed mono or stereo PCM program. A render caller needs a program-level measurement alongside [inter-sample peak](design/measurement.md#inter-sample-peak-estimate); it decides how to apply gain or a ceiling. Keep targets, file operations, preview policy and publication outside the SDK.

## Establish a reference and choose an implementation

- Read [DSP and analysis](architecture.md#dsp-and-analysis), [dependency policy](dependencies.md) and [licensing](licensing.md). Check current ITU-R BS.1770 and EBU Tech 3341 integrated loudness guidance and reference material.
- Review established implementations before choosing a backend. Account for both distribution models, safety, dependency isolation, supported rates and layouts, gating accuracy and memory growth. Do not require a loudness backend for existing kernels or wrap a library solely to rename it.
- Define channel weights, K-weighting, gating blocks and overlap, absolute and relative gates, silence, non-finite samples, short programs and incomplete final blocks. Separate offline storage and finalization from any claimed callback bounds.

## Verify the decision

Compare independently generated reference cases against an established meter. Include mono versus dual mono, a loud passage followed by a quiet passage that changes the gate decision, silence, and equivalent arbitrary partitions. If a shared path is justified and rights are clear, implement and test the smallest reusable contract. Otherwise record the concrete blocker or why a direct consumer dependency is better. Do not add normalization, compression, a limiter or a complete broadcast meter.

Record the evidence in the measurement contract, run applicable workspace checks, then advance the roadmap and this file.
