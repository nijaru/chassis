# Current task — evaluate fixed-rate conversion for offline clips

[Milestone](roadmap.md#active-milestone--fixed-rate-audio-conversion) · [Timing rule](design/media-execution.md#mixed-rate-clip-boundaries) · [Frame counts](design/validation.md#mixed-rate-clip-boundaries)

Can a standalone Rust converter supply project-rate stereo PCM to an offline caller without changing the runtime or requiring a whole-file buffer?

1. Read the [dependency policy](dependencies.md) and [licensing constraints](licensing.md). Screen one existing Rust option for both distribution models, default features, transitives and processing requirements. Use an isolated disposable consumer, not a workspace dependency or copied implementation.
2. Exercise generated impulses and asymmetric stereo signals at 44.1 ↔ 48 kHz. Include a final partial input block and a short clip. Account for converter delay, padding and drain separately. Compare the retained frame count and impulse placement with the absolute timing rule.
3. Vary input partitions while holding converter settings fixed. Check for lost end samples, channel leakage and changed output. Record required storage and any block-size constraints. Distinguish these checks from filter quality, performance and realtime bounds.
4. Record the tested version, configuration, commands, limits and whether this approach warrants further qualification. No public converter API, production dependency, device or codec work in this step.
