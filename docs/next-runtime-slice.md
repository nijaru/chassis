# Current task — independent audio and visual progress

Follow the [media execution contract](design/media-execution.md) and [roadmap](roadmap.md). The [headless example](../crates/chassis-dsp/examples/audio_visual.rs) currently advances audio to each requested presentation. It proves sample selection, not independence under producer lead, display stalls or discontinuity.

## Next experiment

Drive synthetic audio and presentation from **independent** schedules. Start with deterministic interleavings, not wall-clock sleeps or a GPU. Compare a bounded handoff of replaceable measurements with an unbounded offline reference. Reuse existing telemetry only if its ownership and delivery rules fit.

- Exercise late, early, duplicated and missing presentations, variable timestamps, producer overrun, consumer shutdown and a seek back to a previously used sample. Stamp results by stream generation. A measurement from the old generation must never survive a seek, including one arriving late.
- A latest-value slot can overwrite the only eligible result with a future one. Demonstrate that failure. Specify when to hold or show no data under pressure; never present unavailable samples. Do not apply lossy measurement policy to ordered events.
- Compare audio output with presentation disabled. Prove bounded work and storage, no callback allocation, blocking, unbounded retries or callback-side resource destruction. Verify actual concurrent publication separately if introducing it. Do not put unqualified FFT or graphics work on an audio callback.
- Record results and advance this file. Promote only a demonstrated reusable boundary. No scheduler, GPU API, device backend or application graph is required for this experiment.

## Completed foundation

A visual preset migrated and round-tripped without audio topology. Signed rational conversion, per-channel spectral support, padded edges, reset, skipped presentations and the read-ahead negative control passed. Both workspace configurations, portable and native release spectral checks, release state and allocation tests, formatting, Clippy, warning-denied rustdoc, cargo-deny and cargo-machete passed. These are Rust and headless checks, not GPU, device, host or format qualification.
