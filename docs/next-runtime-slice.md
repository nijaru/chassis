# Current task — measurement timing across variable audio blocks

[Milestone](roadmap.md) · [Selection policy](design/media-execution.md#independent-schedules) · [Threaded fixture](../crates/chassis-runtime/tests/presentation.rs)

Feed identical audio in different callback partitions. Keep peak windows on a 128-sample grid, not on callback boundaries. Compare values and availability at equal completed positions with an independent offline reference.

- Include callbacks smaller and larger than a hop, an incomplete final window and a seek mid-window. Do not combine generations or publish partial windows as complete.
- Check stalls and eviction. State whether a reader can observe intermediate hops during a callback. Bound publications by the accepted block limit and verify heap behavior separately.
- Keep timing independent of callback count. Document when publication count is a valid proxy and when a caller would need explicit timestamps.

Keep the experiment in tests. Record checks and advance the task; do not introduce a general scheduler or public transport without a demonstrated need.
