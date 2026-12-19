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

## Execution and ownership

- **Audio:** process every accepted block under its [callback contract](../architecture.md#realtime-and-failure-boundaries). A renderer or GPU may never block audio, hold borrowed buffers beyond the call or force callback-side reclamation. An audio `Processor` remains sample-specific, including event offsets, latency, tail and reset.
- **Control:** share [parameter descriptors and semantic state](component-schema.md) without audio ports. A base value is not a sample ramp or a GPU uniform upload. The destination resolves scheduling and interpolation. A replaceable measurement may coalesce; ordered events such as note releases cannot silently use that policy.
- **Visual:** demand can skip or repeat presentations. This is not permission to skip history updates in a stateful effect. An application must advance that history, restore it or explicitly choose a discontinuity. Treat logical image identity, storage, submitted work and a surface acquisition as distinct lifetimes. Future backends own completion and retirement. Neither GPU handles nor a surface loop belong in the audio runtime.

The [headless example](../../crates/chassis-dsp/examples/audio_visual.rs) renders a monochrome level display from a 48 kHz signal at 30000/1001 fps. It simulates a shared origin and samples **complete** at the request position. It consumes every audio interval, summarizes borrowed bins into an owned value, and holds the latest available result. A second pass checks against full analysis. At the first nonzero request, 1,601 samples have elapsed. The window centered at 1,536 needs samples through 2,048 exclusive; choosing it would read ahead. The eligible center is 1,024. A deliberately skipped or repeated request must not change later pixels.

This is a single-threaded timing proof, not a live queue, codec, GPU backend or callback qualification. An offline application can deliberately use future context or end padding instead. It must specify that different rule when comparing results.

## Architectural audit

| Existing boundary | Decision and reason |
| --- | --- |
| DSP, measurements, gain and repair | Keep direct slice and native sample APIs. Add timing at the operation that knows window support, not an external callback counter. |
| Identity, parameters, controls and CHSS | Separate validated semantic schema and document admission from audio topology and binding. Keep dense lookups local. Preserve custom validation, bounded migrations and wire format. No generic graph identity or serialized GPU resources. |
| Automation, modulation, MIDI, events and transport | Keep sample scheduling in audio. A shared parameter type does not imply identical event delivery. |
| Buffers, process, prepared resources, telemetry and lifecycle | Keep audio aliasing, publication, restart, failure and reclamation contracts. A completed audio block is not a GPU fence. |
| Composition and rendering | Retain serial and parallel audio paths and sequential drain. Do not infer demand scheduling, visual dependency graphs or a master clock from audio routing. |
| Deployment | Keep CLAP semantics and host lifetimes in the adapter. Device streaming, plug-in hosting, graphics and presentation are separate integration decisions. |

A single generic processor would either require a display to keep up with every audio block or let display demand starve audio. Separate domains do risk duplicated scheduling code. Reconsider sharing execution only after independent implementations exhibit the same progress, cancellation, failure and resource-release rules. A shared name such as “frame” is insufficient.

## External comparisons

These are design references, not dependencies or compatibility claims.

- [JUCE playhead](https://docs.juce.com/master/classjuce_1_1AudioPlayHead.html) describes a callback-start observation. [GStreamer synchronization](https://gstreamer.freedesktop.org/documentation/additional/design/synchronisation.html) distinguishes a clock, segment mapping and running time. [FFmpeg AVFrame](https://ffmpeg.org/doxygen/trunk/structAVFrame.html) associates presentation timestamps with time-base units.
- [TouchDesigner cooking](https://docs.derivative.ca/Cook) depends on downstream demand. [Jitter jit.world](https://docs.cycling74.com/reference/jit.world/) allows manual or automatic render scheduling. Neither model makes visual demand a safe driver for continuous audio.
- [wgpu surface textures](https://docs.rs/wgpu/latest/wgpu/struct.SurfaceTexture.html) separate acquiring a renderable surface image from presenting it. That lifetime is not the lifetime of a persistent effect or its history.
