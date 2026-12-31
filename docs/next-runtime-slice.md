# Current task — inspect a prepared high-pass filter

[Milestone](roadmap.md#active-milestone--inspect-a-prepared-high-pass-filter) · [High-pass design](design/equalization.md#first-order-high-pass) · [Capture checks](design/validation.md#first-order-high-pass)

At 5 Hz and 48 kHz, 128 impulse samples suggest almost no DC rejection. A caller inspecting a prepared filter needs its steady-state complex response without choosing a tail length, replaying audio or duplicating coefficient design.

1. Add a non-mutating response query to HighPass following PeakingEq’s cycles-per-sample convention. Evaluate stored coefficients, not the requested cutoff. Handle DC, Nyquist, invalid frequencies and queries very close to both endpoints without cancellation or allocation.
2. Compare against independent references, steady-state tones and finite captures. Exercise endpoint-adjacent cutoffs, distinguish design rounding from evaluation error and verify that queries leave subsequent processing bitwise unchanged.
3. Run focused release and workspace checks. Document what a steady-state response does and does not say about startup, headroom and finite selections.
