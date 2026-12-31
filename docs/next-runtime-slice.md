# Current task — start a high-pass on a known constant input

[Milestone](roadmap.md#active-milestone--start-a-high-pass-on-a-known-constant-input) · [High-pass design](design/equalization.md#first-order-high-pass) · [Step checks](design/validation.md#first-order-high-pass)

If a stream was already resting at a known offset before processing began, assuming silence creates a false step. A low cutoff can let that transient reach a downstream detector for many blocks. The caller may know the preceding level without having a recording to replay.

1. Allow an existing HighPass to start from the steady state of a finite constant preceding input. Preserve the cutoff and ordinary silent reset. Reject non-finite levels without changing history. Keep selection of the level explicit; do not infer it from incoming audio.
2. Verify immediate rejection of the supplied constant, analytic steps to other values, agreement with offset-free processing on exactly representable signals, partition invariance, retry and heap behavior. Demonstrate the difference from a cold start at a low cutoff.
3. Run focused release and workspace checks. Document why this initial condition cannot reconstruct arbitrary prior audio and when a real transition from silence should remain audible.
