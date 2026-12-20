# Current task — independent audio and visual progress

[Milestone](roadmap.md) · [Timing contract](design/media-execution.md) · [Starting example](../crates/chassis-dsp/examples/audio_visual.rs)

First reproduce a lost measurement: publish two windows, then request a presentation between their availability times. A single latest-value slot has already overwritten the only eligible result. Compare a bounded handoff with an unbounded reference using deterministic schedules, not wall-clock sleeps.

## Acceptance checks

- Vary producer lead, display stalls, skipped and repeated requests, shutdown and overrun. Specify when to hold or show no result. Never show future data. This policy is for replaceable measurements, not ordered events.
- Seek back to a previously used position. Reject old-generation results even if they arrive after the seek.
- Compare audio with presentation disabled. Bound work and storage. Check for callback allocation, blocking, retries and resource destruction separately. Keep FFT and display work off the audio callback.
- If the experiment introduces concurrent publication, verify it separately from the schedule simulation. Reuse existing telemetry only if its delivery and ownership rules fit.

Record the result and advance this task. A public queue, scheduler or graphics backend is not required.
