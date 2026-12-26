# Current task — dual-precision effect authoring

[Milestone](roadmap.md) · [External trial](design/validation.md#external-effect-authoring-trial) · [Sample representation](design/authoring-api.md#sample-representation)

Show how to share a processing algorithm between `Process<f32>` and `Process<f64>` without copying the channel loop or requiring a new dependency. Start with the [main-only gain](../crates/chassis-clap/tests/host_main_only.rs) and compare existing dual-precision examples before adding abstractions.

Check both precisions through direct buffers and a dual-precision CLAP entry. Include timed automation, save/reopen and a value that distinguishes f64 processing from an f32 round trip. Compare against precision-appropriate expectations. Keep conversion policy explicit and single-precision components usable. Document the simplest verified pattern and record checks.
