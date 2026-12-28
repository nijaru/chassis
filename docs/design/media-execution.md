# Media execution and time

Share the meaning of values and positions, not the operation that advances every domain. A visual consumer must be able to disappear for a second without changing the audio produced during that second. An offline renderer must be able to reproduce a selected presentation without relying on how quickly a machine ran.

## Which position?

| Quantity | Owner and contract |
| --- | --- |
| Source position | Samples or media ticks relative to a declared origin. Keep presentation timestamps for variable-rate material; do not derive them from a nominal frame count. |
| Analysis support | The actual source interval needed for a result, plus any end-of-input condition. A window's center describes the signal, not when its result is available. |
| Transport | An application's potentially discontinuous playhead. An audio host's sample, second and beat observations need not be mutually convertible. |
| Execution | Progress within a particular stream generation. A block offset has no meaning in a different block. |
| Presentation | A request for an image at a media position. Its wall-clock deadline and eventual display time are separate observations. |

[`TimeBase`](../../crates/chassis-time/src/lib.rs) represents a positive rational number of seconds per tick. It converts signed offsets between grids with corresponding origins. For origin pairs `(s0, d0)` convert `s − s0` once and add `d0`, checking both operations. Floor selects the last tick not later than the position; ceil the first not earlier, including before zero. For a half-open selection of tick starts `[a,b)` use ceil for both bounds. Reject unrepresentable results. No implicit nearest rounding, saturation or accumulating a rounded step: five 1001/30000-second steps at 48 kHz span 8,008 samples, not 8,005.

A time base does not synchronize clocks. Independent devices require measured correspondence and drift policy. A seek, loop or source replacement can reuse the same numerical position: invalidate old results by generation before selecting a new one. Keep source origin, transport mapping, pause and playback speed with the scheduler. Neither `TimeBase` nor an audio `TransportSnapshot` supplies those policies.

## Mixed-rate clip boundaries

For a trimmed clip, pair the first retained source frame T with project frame P. The [timing fixture](../../crates/chassis-time/tests/mixed_rate.rs) uses T = 1,001 and P = 37. A boundary s maps to P + ceil((s − T) × project rate / source rate). Keep that pair for every crop. Recomputing the origin at a rounded cut changes the fractional position of later boundaries.

Map gain steps on the same grid as interval ends. At a crop start, restore the last value mapped strictly earlier. Deliver steps mapped to the start at offset zero, in original order. At a lower project rate, a nonempty source interval can contain no project frame starts. It emits nothing. An edit in that interval can still apply at the first frame of the next crop. Keep edits on the original clip timeline and assign them by mapped position rather than filtering each source crop first. Steps at or beyond the mapped clip end have no target in the clip.

These [checks](validation.md#mixed-rate-clip-boundaries) use frame labels. The time base supplies the rounding operation; placement and edit ordering remain with the caller. This does not convert PCM or determine a filter’s required input history.

## Execution and ownership

- **Audio:** process every accepted block under its [callback contract](../architecture.md#realtime-and-failure-boundaries). A renderer or GPU may never block audio, hold borrowed buffers beyond the call or force callback-side reclamation. An audio `Processor` remains sample-specific, including event offsets, latency, tail and reset.
- **Control:** share [parameter descriptors and semantic state](component-schema.md) without audio ports. A base value is not a sample ramp or a GPU uniform upload. The destination resolves scheduling and interpolation. A replaceable measurement may coalesce; ordered events such as note releases cannot silently use that policy.
- **Visual:** demand can skip or repeat presentations. This is not permission to skip history updates in a stateful effect. An application must advance that history, restore it or explicitly choose a discontinuity. Treat logical image identity, storage, submitted work and a surface acquisition as distinct lifetimes. Future backends own completion and retirement. Neither GPU handles nor a surface loop belong in the audio runtime.

The [headless example](../../crates/chassis-dsp/examples/audio_visual.rs) renders a monochrome level display from a 48 kHz signal at 30000/1001 fps. It assumes a shared origin and counts only samples whose intervals have ended by the requested position. It consumes every audio interval, summarizes borrowed bins into an owned value, and holds the latest available result. A second pass checks against full analysis. At the first nonzero request, 1,601 samples have elapsed. The window centered at 1,536 needs samples through 2,048 exclusive; choosing it would read ahead. The eligible center is 1,024. A deliberately skipped or repeated request must not change later pixels.

This is a single-threaded timing proof, not a live queue, codec, GPU backend or callback qualification. An offline application can deliberately use future context or end padding instead. It must specify that different rule when comparing results.

## Independent schedules

The [block peak experiment](../../crates/chassis-dsp/tests/presentation.rs) schedules audio and display requests separately on one thread. A latest-value snapshot such as runtime telemetry cannot answer a request at sample 129 after blocks ending at 128 and 256 have both arrived. Its publication counter also describes writes, not playback generations.

For one ordered producer, keep the last four completed readings. Hold the newest retained reading ending at or before the request. Show nothing if none qualifies, including when producer lead has evicted every eligible reading. A seek starts empty with a fresh generation; shutdown clears the history and rejects further writes. This is a display policy, not an ordered event transport or an exact offline renderer.

The [threaded fixture](../../crates/chassis-runtime/tests/presentation.rs) publishes the entire four-peak history as one telemetry snapshot. It uses one writer and one fresh channel per playback. Peak accumulation spans callbacks. Every 128 samples the writer publishes immediately, so a racing reader may observe an intermediate hop before the callback returns. A partial final hop is never published, and a seek discards it. Publication number times 128 gives the last complete window end, not the callback end or the device playhead. This requires a known origin, constant hop and no missing writes. Irregular windows or skipped publications need explicit positions or an equivalent mapping. A failed write disables further publication for that playback rather than silently shifting time. A contended read shows nothing. Seeking switches the reader to a different channel; shutdown detaches it. Old writers cannot reach the new storage. The control owner retains storage until all borrows end.

## When to share execution code

A shared timestamp does not require a shared processing loop. If visual demand drives audio, a paused display can stop the audio stream. If every block must wait for presentation, a slow display can miss the audio deadline. Share execution code only when progress, cancellation, failure and resource-release rules agree.
