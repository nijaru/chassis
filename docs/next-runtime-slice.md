# Current task — standalone peaking EQ baseline

[Milestone](roadmap.md#active-milestone--standalone-dsp-foundations) · [EQ contract](design/equalization.md) · [Qualification policy](design/validation.md#standalone-dsp-qualification)

Measure the existing `f64` filter before changing its recurrence, precision, buffer API or history model. The [release tests](../crates/chassis-dsp/tests/eq.rs) already cover an independent frequency response, parameter corners, inverse pairs, reset, partitioning and heap activity. Reuse that evidence. The missing comparison is the cost of real streaming calls and long decays versus sustained block processing.

1. Add a reproducible release benchmark in `chassis-dsp` using the public API and no runtime or format dependency. Include a quick correctness-only mode. Check split output against a continuous run before timing. Consume results and keep setup, input generation and verification outside the timed region.
2. Compare 32, 128, 512 and 2,048 frames on a repeatable broadband signal and an impulse followed by long silence. Keep history across blocks. Include a high-Q case and bypass as a control. Report the decay interval actually reached; do not assume silence implies zero state or subnormal arithmetic.
3. Run `cargo test --locked -p chassis-dsp --release --test eq`, the EQ preview, benchmark preflight and repeated matched measurements. Record the exact commands, revision, conditions, spread and limitations in [validation](design/validation.md). Distinguish batch throughput from individual call timing. Do not gate CI on wall-clock speed.

Finish with a measured finding or an explicit inconclusive result. If a correctness defect appears, reproduce it independently before optimizing. Otherwise advance to linked compression. No new public interface, live device or DAW is needed.
