# Events, Notes, MIDI, and Transport

Status: semantic notes, seven native expressions, opaque MIDI 1/SysEx and MIDI 2/UMP, bounded shared output, source-defined mixed ordering, parameter automation/global float modulation, and musical block-start transport are implemented in core and projected through CLAP. Per-note parameter modulation is unsupported; span processing is a workload-dependent authoring candidate, not a core completion requirement. Public API is not frozen.

## Goal

Provide sample-accurate process-time controls/events that work for effects and instruments without inventing ordering or transport semantics the source format did not provide.

## Time model

Every process-time item Chassis normalizes has a block-relative sample offset or a block-start snapshot semantic.

Relevant families include:

```text
parameter automation trajectories
parameter modulation
note on/off/choke/end
note expression
raw MIDI 1 / SysEx / MIDI 2 UMP
event/transport changes only where the backend actually supplies them
```

Do not require one giant materialized event enum/array merely for conceptual uniformity. The runtime can expose typed borrowed cursors plus optional merged/span views when that can be done without allocation or information loss.

## Ordering authority

Ordering guarantees come from the source backend.

- CLAP provides one input event list sorted in sample order. Preserve that order, including the backend's relative order for equal timestamps.
- VST3 supplies parameter changes and `IEventList` separately, plus `ProcessContext`. It therefore does **not** provide one authoritative cross-family ordering between a parameter point and note/event at the same sample merely because both have offsets.
- Other adapters must be reviewed similarly rather than forced into a CLAP-shaped total order.

Chassis guarantees nondecreasing sample offsets within each source sequence and preserves stronger source ordering when it exists. It must not invent causal ordering between independent backend sequences at the same sample.

A generic span helper may group all boundaries occurring at sample `N` and make their typed changes available for the subsequent audio span. If a product genuinely requires a total cross-family order at an identical sample, that is a capability requirement: an adapter lacking such source information cannot manufacture it faithfully.

`ProcessContext::with_events` borrows parameter, note, and MIDI views. `with_input_order` accepts family indices with exact coverage, preserved family order, and nondecreasing offsets. `ordered_events()` returns that source order, or `None` for independent streams. Withholding parameter trajectories during resource replacement filters this view without changing the remaining note/MIDI order.

Output events are emitted in the order required by the target backend; Chassis rejects decreasing offsets among successfully emitted events.

## Transport

`chassis_runtime::transport` owns validated `TransportSnapshot` observations. `TransportValues` is the candidate input; `TransportSnapshot::new` validates it, and `values()` borrows the immutable result. `ProcessContext` borrows the snapshot for one callback, just as it borrows event streams. `TransportSnapshot::UNKNOWN` supplies an all-unavailable observation without allocation or an inferred clock.

The block-start fields are independently optional:

- play, record, loop-active, and recording-pre-roll state;
- tempo in quarter notes per minute, and source-supplied tempo increment in BPM per sample;
- project position in samples, seconds, and quarter notes;
- time-signature numerator/denominator, current bar start in quarter notes, and zero-based bar number;
- loop endpoints in quarter notes and seconds.

BPM alone cannot recover song phase after seeking or looping. Ordinary song-synced LFOs and sequencers need the host's musical position; the [Surge LFO](https://github.com/surge-synthesizer/surge/blob/main/src/common/dsp/modulators/LFOModulationSource.cpp) uses it for freerun phase. [JUCE's `PositionInfo`](https://docs.juce.com/master/classAudioPlayHead_1_1PositionInfo.html) likewise distinguishes optional timelines, meter, bars, and loop points. These are existing audio-software needs, not a requirement to invent a new Chassis client product.

Positions may be negative during pre-roll or before the project origin. Beats always mean quarter notes, including in meters such as 7/8. Stopped is distinct from unavailable, and an inactive loop can retain known endpoints. Each callback is a fresh observation: no accumulation, automatic seek detection, beat-to-second conversion, or inferred bar geometry. No default 120 BPM or 4/4 is fabricated. Tempo increments require an available positive tempo; absence of an increment does not assert constant tempo. Validation rejects non-finite floating positions/tempo/slope, nonpositive tempo, zero meter components, and reversed or non-finite loop ranges; equal loop endpoints are allowed. It does not require a power-of-two denominator or nonnegative timeline.

CLAP's [transport flags and fields](https://github.com/free-audio/clap/blob/main/include/clap/events.h) control availability. `HAS_TEMPO` supplies BPM/increment; `HAS_BEATS_TIMELINE` supplies song/bar beat fields; `HAS_SECONDS_TIMELINE` supplies song seconds; `HAS_TIME_SIGNATURE` supplies meter. Loop ranges additionally require `IS_LOOP_ACTIVE` and the corresponding timeline flag. CLAP does not establish the validity of inactive endpoints: the pinned validator deliberately poisons them and [NIH-plug's CLAP projection](https://github.com/robbert-vdh/nih-plug/blob/master/src/wrapper/clap/wrapper.rs) also gates their availability on active looping. Core applications may provide known inactive endpoints, but CLAP leaves them unavailable rather than interpreting unspecified storage. Present transport supplies known Boolean states; a null pointer makes every field unavailable.

Malformed available meter, active-loop ranges, or a non-finite slope with a valid tempo reject the callback before DSP. Invalid optional BPM retains the adapter's established recovery behavior: zero, negative, or non-finite BPM and its dependent slope become unavailable, not a fabricated default. The core constructor still rejects invalid supplied BPM. Unavailable fields are not validated. Fixed-point positions become floating semantic units; extreme values may lose sub-unit precision through `f64` rounding.

CLAP has no project-sample-position field. Its [monotonic `steady_time`](https://github.com/free-audio/clap/blob/main/include/clap/process.h) is not song time, and converting rounded seconds to samples would invent precision. Sample position therefore remains unavailable in CLAP even when beat/second timelines are known. Other deployments may supply it independently.

This contract is **block-start only**. CLAP also defines timestamped `CLAP_EVENT_TRANSPORT` updates; they are not exposed by the current input families. A tempo slope is retained as supplied metadata, not a claim that no later update occurs. VST3's separate `ProcessContext` is a mapping reference, not an implemented Chassis deployment. Products requiring intra-block transport changes need a separately qualified timed-source capability; this slice does not supply one. No implicit transport events or source ordering are fabricated.

## Event ports

Audio and event/note ports are distinct schemas.

A component may be:

- audio-only;
- note/event input -> audio output instrument;
- event-only MIDI/note processor;
- multi-event-port where the backend supports it.

Event ports use stable product keys just like audio ports. Runtime/backend numeric indices are derived projections.

Port capabilities should describe dialects/semantics supported rather than forcing every product to claim MIDI, notes, and every future event type.

## Semantic note events

Ordinary instruments should receive semantic note events rather than decode MIDI bytes for note handling.

A note target/address needs enough identity for modern hosts:

```text
NoteAddress
├── stable event port / derived runtime port
├── optional note id
├── optional channel
└── optional key
```

Use [`target.covers(candidate)`](../../crates/chassis-runtime/src/events.rs) for directional wildcard matching. Each specified port, note ID, channel and key on the target requires the same explicit value on the candidate. Unspecified target fields impose no constraint. A target without an ID covers a voice with ID 42 at the same port, channel and key. The reverse is false. Two targets can overlap without either covering the other.

The [instrument probe](../../examples/clap-note-probe/src/lib.rs) uses coverage for expression, release and pending voice completions. A broad completion waits while it would end a matching retrigger. A completion for ID 42 need not wait for a retrigger without an ID. [Both cases are tested](validation.md#wildcard-note-targeting). Source legality, voice allocation and feedback timing remain caller decisions.

Use [`event.with_port(destination)`](../../crates/chassis-runtime/src/events.rs) to forward a semantic note to a concrete port. It replaces the port even when the source port is unspecified. Offset, operation, velocity or expression, note ID, channel and key remain unchanged, including unspecified fields. The edit does not check the schema or select a route. For output, ordinary notes need a compatible output port, but `End` reports completion on the original input port. [Direction checks](validation.md#semantic-note-port-edits) still apply after an edit.

The native semantic families are:

- note on/off;
- forced termination/choke where supported;
- note end/output notification where meaningful;
- velocity;
- tuning;
- per-note expression.

Before stabilizing the supported event subset, challenge its mapping assumptions against the relevant CLAP/VST3/AU/MIDI source contracts and bounded fixtures. This does not require implementing every adapter or event capability. Adapters expose only capabilities whose semantics they can preserve or whose degradation policy is explicit; unsupported targeting remains unsupported rather than flattened.

## Note expression

`NoteExpression` validates finite held sets for volume (`0 < x <= 4`), pan, tuning (`-120..=120` semitones), vibrato, expression, brightness, and pressure. All dimensions except volume/tuning use `0..=1`. These are note controls, not persistent parameters or per-note parameter modulation.

CLAP maps all seven native dimensions without rescaling. An onset-sample expression must affect all samples generated by the addressed new voice, even when it precedes the note-on in the list. The instrument fixture buffers those preceding expressions within the declared input bound. Expressions at later offsets apply when received.

Keep unlike format-specific dimensions separate unless their conversion semantics/ranges are specified.

## Raw MIDI

`MidiEvent` preserves sample offset, concrete event-port identity, and portable live/do-not-record annotations. `MidiMessage::Short` contains exactly three opaque bytes, including unused bytes supplied by the source. `MidiMessage::SysEx` borrows an opaque payload, including empty or unframed data. Neither path validates musical grammar, normalizes padding, converts zero-velocity note-on, nor parses or reassembles messages.

`MidiEvents` admits an immutable indexed `MidiEventSource` under event-count and aggregate SysEx-byte bounds. Length, metadata, and payloads must remain stable across traversals of one callback. Runtime admission checks the actual cached counts against the activation's `MidiEventLimits`, even if the source view was constructed with looser limits. Payload bytes are not traversed merely to validate lengths.

Payload loans cannot outlive their source. A receiver retaining data must copy it into independently owned bounded storage; callback copies require preallocated capacity. CLAP input payloads live through process, while output payloads need live only through `try_push`. A retaining host must copy both the descriptor and its payload before returning. Copying a Clack event wrapper or `EventBuffer` does not deep-copy SysEx.

`EventDialect::Ump` declares opaque Universal MIDI Packet capability; CLAP maps it to its format-named MIDI 2 dialect. `MidiMessage::Ump([u32; 4])` preserves four numeric storage words, including unused words. This is an opaque transport envelope, not a UMP stream parser: it does not infer packet length, validate message grammar, normalize trailing words, swap byte order, or convert protocols. UMP can encode MIDI 1 or MIDI 2 messages; either requires the port's `Midi2` transport capability. Short/SysEx instead require `Midi1`. Each input and output is checked against its actual message dialect and port direction.

All three representations use the same MIDI source, family order, event-count/attempt limits, and sink. Fixed UMP storage consumes event capacity, not SysEx bytes; MIDI 2-only input needs no SysEx budget. Variable-length streams, protocol interpretation, discovery, and MIDI 2 device compliance are outside this contract.

## Parameter automation trajectories

Parameter automation is process-time control data but need not be represented as a literal mixed `Event` enum.

Chassis preserves source semantics at minimum as:

```text
Set
  sample offset -> target value

Linear segment/ramp
  start sample/value -> end sample/value
```

Core float trajectories support both plain and normalized coordinates. [Parameters/state](parameters-state.md#trajectory-portability-before-stabilization) owns interpolation domains, explicit source anchoring, mixed-point ordering and completed-coordinate publication. Normalized coordinates are mapped before plain modulation; CLAP still supplies plain sets, not normalized ramps.

Mapping requirements for a selected adapter (not support claims for VST3 or Audio Units):

- VST3 parameter queues are piecewise-linear approximations; preserve those segments.
- Audio Unit explicit ramp events remain linear ramps with supplied duration/end value.
- CLAP core parameter-value events are timestamped values without a ramp-duration primitive, so preserve them as sets unless another supported capability supplies richer semantics.

Never expand ramps into one allocated event per sample. Parameter cursors evaluate constant/linear spans lazily from bounded state.

Host trajectory reconstruction and product smoothing remain separate. Chassis adds no product smoothing by default. Boolean sets, including explicit bypass, use an allocation-free stepped cursor in this same ordered stream; they do not admit linear ramps or gain a separate timing lane.

## Global parameter modulation

Base sets, linear endpoints, and opted-in global float modulation share one `ParameterEvents` sequence and activation budget, preserving stronger source order such as CLAP's mixed list. Modulation events replace finite held plain-unit additive amounts without overwriting base values. Effective cursors add and clamp; base interpolation ignores modulation points. Reset/reactivation/state load preserve this external signal; saves exclude it. [Parameters/state](parameters-state.md#global-additive-float-modulation) owns the full contract.

CLAP accepts exact global addressing only: each raw note/port/channel/key field must equal `-1`. Unsupported targeting, non-finite amounts, and malformed recognized records fail processing before DSP; void flush rejects the invalid recognized batch before mutation. Do not flatten targeting or split the source list in ways that invent ordering. Per-note parameter modulation remains unsupported; native note expression is a separate supported stream.

## Span processing

A common ergonomic view can expose contiguous audio ranges bounded by any relevant change:

```text
current state for frames 0..17
boundary at 17:
  parameter changes for 17
  note/event changes for 17
frames 17..64
...
```

This groups by timestamp without claiming an undefined order between independent event families at one timestamp.

Within a boundary, typed family views preserve the source order they actually possess. Products that only care about parameters do not pay to materialize notes/MIDI, and vice versa.

A ramp does not create a boundary at every sample; its cursor/trajectory remains evaluable/vectorizable across the span.

## Storage and bounded work

Prefer borrowed adapters/cursors over copying host event arrays.

If a backend requires normalization/merge scratch, allocate it before processing from declared/observed activation requirements. Capacity/overflow behavior must follow the semantic importance of the data:

- do not silently drop automation or note events merely because an arbitrary framework queue filled;
- where loss would violate product correctness, fail/contain according to the adapter contract rather than produce knowingly wrong output;
- display-only telemetry has different drop semantics and belongs to the telemetry contract, not this input-event path.

Choice events carry setup-resolved parameter-local `ChoiceIndex`, not stable identifier text. Stable IDs remain control/persistence metadata; event validation does not scan host-controlled strings.

The processor never triggers unbounded allocation merely because a host delivered many events. Where the host API permits querying event count, validate/bound work against the current process call and implementation limits with an explicit failure path.

## Output events

Instruments/MIDI processors need a realtime-safe output sink that:

- preserves sample offsets;
- reports target rejection/capability limits;
- does not allocate/block;
- exposes only event classes that can be represented;
- keeps product ownership of retry/drop policy when a target cannot accept output.

`ProcessBlock::try_push_note_event` and `try_push_midi_event` share one caller-owned `EventSink` accepting `OutputEvent`. One successful-output offset orders both families; neither can bypass the other. Both validate block offsets and port direction/dialect. MIDI targets a concrete output port supporting the message's `Midi1` or `Midi2` dialect.

`ProcessConfig::with_max_output_note_events` and `with_midi_output_limits` bound each family's attempts, including invalid or rejected attempts; defaults are zero. Attempted SysEx bytes are charged before target validation/dispatch and are not refunded on failure. An oversized attempt exhausts the remaining byte budget without dispatch; short MIDI remains eligible while its event-attempt budget remains. There is no hidden retry or payload copy. With a positive budget, processing without a sink reports `NoSink` rather than dropping events.

Ordinary output notes/expression address output ports. Voice-end feedback instead addresses the original input port and note tuple. CLAP `NOTE_END` is plugin-to-host only and does not require a fabricated output port. Products must not end a matching voice that remains alive after a same-block retrigger.

For semantically essential output, silent drop is not an acceptable generic framework default. A product may propagate rejection through `ProcessError`; CLAP then returns processing failure without logging or endpoint completion. Already written audio, DSP history, and delivered events are not rolled back.

## Compatibility principle

Adapters lose semantics only when the target cannot represent them, and any degradation is explicit/capability-checked.

Valid examples may include semantic notes -> MIDI 1 when identity/expression loss is acceptable to the declared product capability. Invalid examples include silent block quantization of sample-accurate automation, discarding required note IDs, inventing cross-family order at equal offsets, or replacing source-defined ramps with an unrelated framework curve.

## Current implementation and remaining projection

CLAP requires one explicit `ClapNotePort` binding per schema event port, including one supported preferred dialect. Stable IDs are unique within a direction; direction-local host indices are derived by ID order and translated to schema-wide dense indices. Ports may support any combination of native notes, MIDI 1/SysEx, and MIDI 2/UMP; supported bits are advertised independently with no implicit conversion. Native-capable host indices must fit nonnegative `i16`; MIDI-only indices use `u16`. Unsupported dialects, unrepresentable names/IDs, and incomplete mappings fail setup.

The adapter validates the complete raw list before DSP, with independent total-input, parameter, note, MIDI, and aggregate input SysEx-byte bounds. Declared MIDI inputs require a positive common event bound; MIDI 1 additionally requires a positive SysEx-byte bound. Known records require exact sizes. Native addressing accepts only `-1` as a wildcard; note-on requires concrete port/channel/key, including at zero velocity. Off velocity is validated; choke's unused velocity is ignored. Unknown event spaces/types remain ignored; host-sent note-end, malformed records, incompatible port dialects, and unknown MIDI header-flag bits fail processing. Both defined MIDI annotations are preserved. Parameter flush remains a separate parameter-only control path.

Activation scratch stores MIDI metadata and SysEx host indices/sizes, never callback-borrowed payloads or host pointers. A callback-local source reacquires checked records and loans payloads only after byte/representability/null guards. Empty null payloads need no dereference. Valid live host storage, extent, initialization, and immutability remain CLAP provider obligations; nonnull pointers alone cannot establish them.

The exported [note probe](../../examples/clap-note-probe/src/lib.rs) is an output-only stereo instrument with two native input ports, both precisions, mixed-order-sensitive strike controls, all seven expressions, and essential voice-end feedback. It exercises a non-effect deployment without a new lifecycle or product synth framework.

The zero-audio [MIDI probe](../../examples/clap-midi-probe/src/lib.rs) routes three inputs to three outputs without interpreting bytes or words. Its primary pair supports MIDI 1 and MIDI 2, its secondary pair MIDI 1 only, and its third pair MIDI 2 only. Its timed Boolean enable control makes equal-offset parameter/MIDI ordering observable. ABI tests use a deep-copying output capture rather than retaining host payload pointers.

[Product-originated gestures](parameters-state.md#product-originated-edits-and-modulation) belong to the core control protocol. Per-note parameter modulation remains an unsupported extension candidate; span/segment processing needs demonstrated authoring or execution-cost benefit. Qualify each selected capability at its actual core/deployment boundary rather than requiring every candidate before core stability.
