# Current task — reach a live target on an exact frame

[Milestone](roadmap.md#active-milestone--reach-a-live-target-on-an-exact-frame) · [One-pole smoothing](design/gain.md#live-control-smoothing) · [Authored runtime ramps](../crates/chassis-runtime/src/render.rs)

A caller fading a live path to silence needs a definite last frame before switching or retiring it. Exponential smoothing does not guarantee arrival. Runtime ramps project authored source coordinates into parameter events, whereas this standalone caller starts at its current scalar value and knows only the destination and duration.

1. Provide a standalone linear scalar transition with finite initial and target values and an integer frame duration. Define zero and one frame, interruption from the current value, exact arrival and hold. Keep the choice of units and switching policy with the caller. Avoid accumulating rounded increments or requiring a component.
2. Verify closed-form values, exact endpoints, interrupted and reversed fades, large durations, opposite finite extremes, invalid edits and heap behavior. Demonstrate a stereo fade to exact silence across arbitrary partitions with one update per frame.
3. Run focused release and workspace checks. Document how the frame convention differs from inclusive authored endpoints and a one-pole time constant.
