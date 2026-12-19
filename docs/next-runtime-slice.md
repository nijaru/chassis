# Current task — short PCM gap repair

Evaluate the [active milestone](roadmap.md#active-milestone--short-pcm-gap-repair) for restoring a caller-selected damaged interval and for reconstructing a short missing span of otherwise continuous PCM. The application identifies the gap and chooses whether to use the result. Do not add click detection, a repair workflow, a document model or a quality score.

Read [DSP and analysis](architecture.md#dsp-and-analysis), [dependency policy](dependencies.md) and [licensing](licensing.md). Compare established short-gap methods against a simple linear baseline before committing to an algorithm. Decide whether a standalone reusable kernel is warranted. Keep the known-good context distinct from the half-open write interval and define failure behavior for insufficient context, invalid values and unsupported lengths.

- Withhold known samples from constant, sloped, tonal and transient signals. Compare reconstructed samples and boundary discontinuities against the original and the baseline. Include a counterexample where reconstruction is unreliable. Do not equate synthetic error metrics with listening quality.
- Verify independence from the corrupted samples, unchanged bits outside the write interval, channel isolation, deterministic results and no partial writes on rejection. Distinguish local PCM edits from subsequent stateful processing, which may change later output.
- Implement only if evidence supports a small general-purpose contract. Otherwise document why direct application logic or an existing library is preferable. Keep selection, audition and acceptance out of the SDK.

Record the decision and checks in the owning design document and advance the roadmap and this file.
