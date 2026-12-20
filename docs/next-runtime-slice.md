# Current task — concurrent measurement delivery

[Milestone](roadmap.md) · [Selection policy](design/media-execution.md#independent-schedules) · [Schedule reference](../crates/chassis-dsp/tests/presentation.rs)

Test whether a real reader can observe coherent, time-stamped measurements without delaying audio. Start with the existing runtime telemetry publication rules. A snapshot of bounded history is an alternative to a queue; do not assume a single latest reading suffices.

- Compare quiescent reads against the schedule reference. Under contention, specify bounded failure or hold behavior. Reject torn, future and stale-generation readings.
- Stall the reader while the producer advances. Exercise seek, late publication, reader disconnect and shutdown. Destroy shared storage off audio.
- Verify concurrency separately from numerical output and callback heap bounds. Use controlled interleavings, not sleeps. Document memory ordering, work bounds and any target assumptions.

Keep the experiment private to tests until a caller needs a shared API. Record checks and advance this task. No device, graphics backend or clock synchronization is required.
