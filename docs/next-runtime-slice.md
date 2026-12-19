# Current task — fixed peaking EQ

Implement the [active milestone](roadmap.md#active-milestone--fixed-peaking-eq) in `chassis-dsp`. Two independent PCM paths need different fixed EQ settings while preserving history across arbitrary block boundaries. Keep the kernel usable on samples without a runtime, channel layout or project model.

## Establish the numerical contract

Read [DSP and analysis](architecture.md#dsp-and-analysis), [dependency policy](dependencies.md) and [licensing](licensing.md). Review established implementations and the peaking EQ definition before selecting an approach. Document the gain and Q conventions, supported sample rates and frequencies, precision and behavior for invalid or numerically unstable settings. Do not copy outside code without review.

## Implement and verify

- Prepare fixed settings off the callback. Keep history independent per channel and provide a reset to silence without changing the settings. Do not add an EQ plug-in, preset system or animated coefficient changes.
- Check unity, boost and cut at center and away from center against an independent response reference. Cover near-boundary settings, invalid inputs and numerical stability. Verify whole-buffer versus partitioned processing including empty and short blocks, reset and isolation between channels.
- Exercise distinct settings on two streams and verify a replayed preview against a full crop. Check allocation behavior separately. Keep placement, summing and audition policy in the caller.

**Stop** when a public buffer caller and reference tests demonstrate the filter. Record the contract and checks, run workspace verification and advance the roadmap and this file based on the next demonstrated need.
