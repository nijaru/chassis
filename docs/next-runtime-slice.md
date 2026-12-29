# Current task — render a source-aligned FIR selection

[Milestone](roadmap.md#active-milestone--render-a-source-aligned-fir-selection) · [FIR priming](design/fir.md#priming-a-preview)

A symmetric FIR with delay D needs input through frame i + D to center output on source frame i. Resetting at a selection boundary or draining at its end loses context available in a full render.

1. Build a standalone DSP example using the prepared complementary FIR and caller storage to preview a half-open source range. Include up to D real samples on each side and use silence only outside the source. Avoid full-prefix replay, whole-file scratch and new runtime dependencies.
2. Compare both bands bitwise with aligned full-render crops across every interval of representative short sources, including empty ranges and selections wholly within the final D frames. Check reconstruction, repeated seeks, invalid ranges, partitioning and heap behavior separately.
3. Run focused release and workspace checks. Document the coordinate mapping, required lookahead and storage bounds. Keep selection policy with callers.
