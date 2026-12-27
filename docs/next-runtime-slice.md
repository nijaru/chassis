# Current task — test held-gain evaluation

[Milestone](roadmap.md#active-milestone--mixed-audio-execution) · [Cost isolation](design/validation.md#mixed-execution-cost-isolation) · [Walkthrough gain](../examples/stereo-gain/gain.rs)

The largest measured difference was between separate direct passes and manual managed gain. It includes several different operations. Test whether per-frame control evaluation is worth changing before optimizing the runtime.

1. Compare the existing managed gain with a benchmark-local variant that resolves a held coefficient once when there are no parameter events. Keep the same schema, activation, runtime admission, stereo traversal, arithmetic and output publication. Use the ordinary cursor path for edited blocks. Do not assume a held value just because endpoints agree.
2. Check non-unity gain, sparse changes followed by empty blocks, ramps and completed values. Preserve rejection, frame bounds and zero-frame behavior. Run matched release measurements at 8, 32 and 64 frames, retaining paired results and observer controls.
3. Decide whether any measured benefit warrants a separate implementation change. Keep the shared walkthrough, deployment consumers and public APIs unchanged during this trial. Run focused release, parameter and composition regressions. No device, DAW or timing threshold in CI.
