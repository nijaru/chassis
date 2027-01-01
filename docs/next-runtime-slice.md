# Current task — sweep a control at constant speed

[Milestone](roadmap.md#active-milestone--sweep-a-control-at-constant-speed) · [Periodic phase](design/phase.md) · [Mono sends](design/stereo.md#mono-sends)

A triangle control moves at a constant slope between reversals. It can sweep a pan or gain repeatedly without restarting a ramp, even when the caller changes rate or direction.

1. Expose a read-only bipolar triangle from the stored phase, with the same zero crossings and peak positions as sine. Fold in integer ticks before conversion so tiny distances from zero survive. Keep advancement, depth and scheduling separate.
2. Check endpoints, one-tick neighbors, slopes, symmetry and bounds against independent references. Drive a repeating pan through reversals and pauses across block splits. Check heap activity.
3. Run focused release and workspace checks. Document how to map to a unipolar control, rounding near peaks and the aliasing limits of a triangle that is not band-limited.
