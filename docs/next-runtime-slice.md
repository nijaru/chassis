# Current task — smooth changing control targets

[Milestone](roadmap.md#active-milestone--smooth-changing-control-targets) · [Gain envelopes](design/gain.md) · [Dynamics](design/dynamics.md)

A caller applying live gain targets cannot know the next target in advance. Jumping directly changes sample amplitude abruptly. Interpolating over the current block makes timing depend on the caller’s partition. A standalone one-pole smoother can approach a target from the current value without predicting future edits.

1. Provide a standalone scalar f64 smoother with explicit initial value, sample rate and time constant. Define the first update, zero-time behavior, reset, retargeting and finite numerical limits. Keep the choice of units, control mapping and whether to smooth with callers. Do not silently smooth runtime events or authored ramps.
2. Check steps against the exponential reference at multiple rates, interrupted transitions, constant targets, invalid settings, arbitrary partitions and heap behavior. Exercise a stereo gain consumer that advances the smoother once per frame, not per channel. Compare the timing convention with compressor attack and release before deciding what arithmetic to share.
3. Run focused release and workspace checks. Document the distinction between a time constant and an exact-duration ramp and how to avoid an artificial startup transition.
