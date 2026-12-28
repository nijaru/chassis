# Current task — map source edits onto a different project rate

[Milestone](roadmap.md#active-milestone--mixed-rate-source-timing) · [Independent schedules](design/media-execution.md#independent-schedules) · [Time conversion](../crates/chassis-time/src/lib.rs)

Use a headless caller with a 44,100 Hz source and a 48,000 Hz project. Establish which project frames belong to a placed source interval and when a source-timed gain step first applies. Do not change the existing single-rate walkthrough.

1. Choose and document an origin and half-open boundary rule. Use `chassis-time` to map absolute source offsets, not a sum of rounded block lengths. Account for placement separately from the source trim.
2. Compare adjacent crops, a complete interval and differently partitioned delivery against an independent exact-ratio reference. Cover a nonzero source trim, a fractional boundary, a step exactly on a shared boundary and a long sequence that exposes cumulative rounding error.
3. Verify no missing or duplicated project frames or edits. Include a negative control with rounded block lengths. Check the reverse rate direction if the boundary rule can collapse a nonempty interval.
4. Keep this a timing check. Use labelled frames or already converted PCM; do not claim resampling, filter quality, converter delay compensation or device synchronization. Record whether the current time API suffices before proposing any shared helper.
