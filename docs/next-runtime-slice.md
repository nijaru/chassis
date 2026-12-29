# Current task — compare aligned renders without fitting gain

[Milestone](roadmap.md#active-milestone--compare-aligned-renders-without-fitting-gain) · [Constant-gain fit](design/measurement.md#constant-gain-fit)

A constant-gain fit can give zero residual for an inverted render. A caller testing whether two routes produce the same audio needs an unadjusted null comparison, including the location of a short discrepancy that RMS alone can hide.

1. Measure peak absolute difference and RMS difference over aligned, equal-length samples without adjusting level, polarity or delay. Locate the first peak error. Define exact agreement, ties, empty input, invalid samples and overflow.
2. Verify isolated and sustained errors, gain and polarity mismatches, mixed precision, extreme scales and no heap activity. Exercise a real pair of equivalent renders without weakening existing bitwise checks.
3. Run focused release and workspace checks. Document frame origin, units and the difference between a numerical null, bitwise equality and a fitted residual.
