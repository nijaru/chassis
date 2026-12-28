# Authoring API and Convention Model

The [pre-alpha SDK baseline](sdk-baseline.md) covers direct embedding and CLAP export. `ComponentSchema`, `BoundComponent<C>` and `InstanceRuntime<P>` own the schema, bound definition and live instance respectively.

This guide covers implemented APIs. The [effect authoring redesign](effect-authoring.md) describes proposed simplifications and their acceptance checks.

## Goal

A normal audio component should mostly contain:

- one coherent immutable component schema;
- DSP/runtime state and processing;
- optional custom persistent state;
- optional editor/application integration.

Chassis should own repeated audio-runtime plumbing, state lifecycle, timing/event semantics, validation, deployment integration, and tooling without hiding realtime costs or compatibility identity.

Use a component when you need managed controls, state or deployment. For a kernel or measurement on caller-owned samples, ordinary Rust functions and stateful types are enough. Keep them independent of the component so a batch analyzer or another processor can reuse them.

## Current explicit model

```text
Component
  immutable definition / processor factory
  exposes one coherent ComponentSchema
  default_custom_state / validate_custom_state / state_migrations
  activate(config, parameters, custom_state) -> Processor

BoundComponent<C>
  control-side definition and captured schema generation

ComponentSchema
  semantic state identity/version when persistent
  owned-capable audio ports
  AudioIoPolicy
  owned-capable event ports
  parameters
  stable -> dense setup lookup

InstanceRuntime<P>
  owns one validated ComponentSchema generation
  durable ParameterStore + custom semantic state
  held external modulation, independent of saved state
  inactive/active lifecycle
  validated + policy-accepted audio configuration
  active Processor ownership
  activation-scoped latency and completed active tail snapshots

Processor
  exclusive active DSP/runtime-history owner
  caches activation-resolved dense identities/resources
  reset / restart request / latency / tail

Process<S>
  sample-representation-specific processing capability
  process(ProcessBlock<S>) -> Result<(), ProcessError>
```

The ownership split is the durable contract; exact convenience API spelling remains pre-alpha.

## Runtime construction

The runnable [stereo gain example](../../crates/chassis-runtime/examples/embedded_gain.rs) defines a component, resolves a typed gain handle, activates stereo I/O, and processes caller-owned buffers with a gain step at frame 2. It then restores the saved parameter into a fresh instance before activation. It uses only the public `chassis-runtime` API; no device, host, or CLAP adapter is involved.

`BoundComponent::new` captures the schema and validates complete defaults once. Use `bound.instantiate()` to create an inactive runtime. Use the same binding for activation and complete or prepared-state loads. It can create multiple runtimes; an independent binding with an equal schema cannot take its place. Only the runtime and active processor need to move to audio. Set up ports and handle state off audio; pass borrowed event and buffer views into each block.

### Embedded compressor

Run `cargo run --locked -p chassis-runtime --example embedded_compressor`. This [direct host and component](../../crates/chassis-runtime/examples/embedded_compressor.rs) use the [standalone stereo compressor](dynamics.md) through a development dependency. Default production runtime builds still have no dependencies. Activation prepares one linked detector at the supplied rate and resolves the stable `mix` parameter. Unsupported compressor rates fail activation.

Both `Process<f32>` and `Process<f64>` call one frame transform. Supply finite PCM with headroom in the output format. The insert widens f32 input exactly, runs the detector and wet/dry blend in f64, then rounds the completed sample once. The standalone compressor still processes f64. This differs from the [gain walkthrough](../../examples/stereo-gain/gain.rs), which rounds its coefficient before multiplying f32 samples.

A set at frame n affects that sample. The processor advances wet history even at zero mix, then linearly blends dry and wet amplitudes. It reads both channels before replacing either. The schema permits one stereo pair, and endpoint channel indices identify left and right regardless of traversal order. A successful block commits the final wet amount. Reset and reactivation clear gain history but retain the completed control. Release changes future gain without producing audio from silence, so both output tail and latency are zero.

`cargo test --release --locked -p chassis-runtime --example embedded_compressor` compares 103 frames at block sizes 1, 17, 31 and 64 against standalone processing. Freezing the wet path gives different results at both dry-to-wet transitions. Tests also cover out-of-order split and paired buffers, state after every block, reset and reactivation. Heap probes cover event assembly and in-place processing, split/paired processing and reset. The example scans four scheduled changes per block; DSP uses one forward parameter cursor, one compressor step and two blends per frame, with no sample scratch. These checks do not establish callback deadline margins or plug-in conformance.

The [dual-precision checks](validation.md#dual-precision-embedded-compressor) include a split ramp with separate input and output buffers.

## Component schema authority

`Component::schema()` is the sole component metadata authority. Audio ports, event ports, parameters, audio-I/O policy, and semantic state identity are one validated generation rather than separate trait methods that can drift.

A component schema owns semantic persistence identity separately from deployment identities:

```text
ComponentId + StateSchemaVersion
    semantic state/preset/project identity

CLAP ID / VST3 class ID / AU codes / bundle IDs
    deployment projections
```

Identity-less schemas remain valid for transient/embedded components; a deployment that persists state can require an identified schema.

The model has been exercised through direct non-plugin runtime clients and CLAP deployment with conventional effects, zero-audio event processors, instruments, multiple output buses, multiple legal layouts/sidechain, and runtime-owned dynamic metadata. These cases share the same component/runtime lifecycle.

Implement `ClapExport` on a type owned by the plug-in crate. Its associated `Component` can come from a different, runtime-only crate: the export supplies stable CLAP IDs, metadata, event budgets, and a factory for that component. No wrapper or forwarding implementation of `Component` is needed. The factory creates one definition per instance on the main thread; the definition need not implement `Default` or `Send`.

The [conformance export](../../examples/clap-conformance/src/lib.rs) uses this split. Its [runtime-only DSP](../../examples/clap-conformance/dsp/src/lib.rs) also runs in a [direct embedding](../../examples/clap-conformance/dsp/examples/embed.rs).

Declare `ClapExport::CLAP_DESCRIPTOR` with `ClapDescriptor::new(id, name)` and struct update syntax for the other fields. Optional fields default to empty, not inferred product metadata. A one-product crate can use `env!("CARGO_PKG_VERSION")`. Both precision factories preserve the declaration. [Identity/export metadata](identity-metadata.md#clap) owns the deployment identity contract.

## Stable versus dense identity

Authoring/setup identity and realtime identity are intentionally different:

```text
AudioPortKey       -> AudioPortIndex
EventPortKey  -> EventPortIndex
ParameterKey  -> ParameterIndex
```

Stable keys are readable compatibility identities. Dense indices are immutable schema-local projections used after setup.

Processors that need named ports resolve them during activation and store the dense indices in processor state. They do not perform stable-string lookup in the callback.

```rust,ignore
fn activate(&self, config: &ActivationConfig<'_>, parameters: &ParameterStore, custom: &[StateEntry]) -> Result<MyProcessor, Error> {
    Ok(MyProcessor {
        main_in: config.schema().audio_port_index(&MAIN_INPUT).unwrap(),
        main_out: config.schema().audio_port_index(&MAIN_OUTPUT).unwrap(),
        // DSP resources...
    })
}
```

Audio callback endpoints are dense-only. Note/event callback addressing likewise uses `EventPortIndex`; stable audio/event strings remain in setup/schema metadata.

## Effect conventions belong above neutral core

Neutral core semantics do not assume a plugin or stereo effect. Conventional helpers provide the common case without changing that model.

`ComponentSchema::stereo_effect(...)` and `stereo_effect_with_state(...)` create an ordinary schema with stereo main input/output and an optional stereo sidechain, backed by an explicit `AudioIoPolicy`.

For **one stereo input and one stereo output only**, follow the [gain example](../../crates/chassis-runtime/examples/embedded_gain.rs). The main-only constructor supplies both port descriptors and the single legal layout. Inside `Component::schema`:

```rust,ignore
ComponentSchema::stereo_main_with_state(id, version, vec![GAIN.descriptor()?])
```

Activate with `DEFAULT_EFFECT_CONFIGURATION` directly. In the [CLAP export](../../crates/chassis-clap/tests/host_main_only.rs), explicitly select the matching projection and supply the product's stable parameter ID:

```rust,ignore
const CLAP_AUDIO_PORTS: &'static [ClapAudioPort] = &chassis_clap::STEREO_MAIN_AUDIO_PORTS;
const CLAP_PARAMETER_IDS: &'static [(&'static str, u32)] = &[(GAIN.key(), 77)];
```

The main ports retain ID 0 in each direction and reciprocal in-place pairing. Leaving the default CLAP mapping on a main-only schema fails setup: it references an undeclared sidechain. Existing sidechain-capable exports keep their original mapping.

Run the [walkthrough’s test](../../examples/stereo-gain/plugin.rs) in the export crate before packaging:

```rust,ignore
#[test]
fn audio_ports_match_component() {
    chassis_clap::validate_audio_ports::<Export>().unwrap_or_else(|error| panic!("{error}"));
}
```

This creates one definition and obtains its schema, so run it off audio on a thread suitable for the factory. The check returns a non-exhaustive `AudioMappingError`. For example, `UnknownMappedPort` carries the undeclared key; the message for `audio.sidechain` points to `STEREO_MAIN_AUDIO_PORTS`. The [same mapping and policy checks](audio-ports.md#default-effect-convention) run again on the actual instance. This is not compile-time validation and does not test defaults, parameter or event mappings, activation, package loading or a host.

The layering is:

```text
neutral ComponentSchema
     |
     +-- conventional effect helper
     +-- future instrument/helper conveniences when repeated use earns them
     +-- custom/multibus schema
```

Do not add helper-specific lifecycle or processor traits. Add another convenience only when materially different clients repeat the same declaration pattern.

## Audio I/O and buffers

Port descriptors define what ports exist. `AudioIoPolicy` defines which complete active-port/layout combinations are supported. Runtime activation performs structural validation, policy acceptance, and stable-key -> dense-index resolution before product resources are created.

The initial policy forms are deliberately small:

- any structurally valid configuration, chosen explicitly;
- one of an enumerated set of whole configurations.

That is sufficient for current effect, instrument, sidechain/layout-switching, multi-output, and dynamically constructed fixtures. Do not add a rule language until a real component needs a configuration family that is impractical to enumerate.

`ChannelBuffer<S>` preserves already-proved relationships:

- exact in-place;
- separate input/output;
- input-only;
- output-only.

`ProcessBufferSource<S>` lends a stack-owned iterator over safe channel views. `ProcessBlock<'_, S>` hides the source type: use `for_each_channel` for independent channels, `try_for_each_channel` for early-stopping fallible work, or `with_channels` to retain multiple views together for stereo/multichannel DSP. No callback-owned channel vector or scratch copy is required. Match `ChannelBuffer::Separate` to borrow disjoint input/output slices simultaneously; match `InPlace` for its single mutable slice.

For a stereo effect with only the main pair active, pass two caller-owned planes directly. Each must contain exactly the number of frames in the context. The [gain example](../../crates/chassis-runtime/examples/embedded_gain.rs) uses arrays; the [device probe](../../tools/device-probe/src/lib.rs) borrows slices.

```rust,ignore
let events = ParameterEvents::new(events, frames, max_events)?;
let context = ProcessContext::new(ProcessMode::Offline, &TransportSnapshot::UNKNOWN, events);
runtime.process_stereo_in_place(context, &mut [left, right])?; // left and right are &mut [S]
```

Use `runtime.process` with explicit channel views for active sidechains, additional buses or separate input and output.

`InstanceRuntime` validates dense endpoints against the activation-owned resolved configuration before product DSP, rejecting unknown/inactive ports, wrong direction, and out-of-range channels. Adapters still own raw-pointer, aliasing, null-buffer, and other backend-specific proofs before constructing safe core views.

For independent sample transforms, [trim/bypass](../../examples/clap-conformance/dsp/src/lib.rs) uses the same loop for in-place and separate channels:

```rust,ignore
let gain = self.gain.cursor(block)?;
block.try_for_each_channel(|mut channel| {
    if matches!(channel, ChannelBuffer::InputOnly { .. }) {
        return Ok(()); // This effect ignores its optional sidechain.
    }
    let mut gain = gain.clone();
    channel.try_map_samples(|frame, input| Ok(input * gain.value_at(frame)?))
})
```

The transform receives each input value and returns its replacement. It requires a pair; it never treats an unpaired output as silence. The processor decides which channels to skip and how to advance controls. For a kernel that needs a whole mutable slice, `copy_input_to_output()` initializes separate output with one bounded copy. For a linked main pair, use [`try_map_stereo`](process-buffers.md#linked-stereo-frames) and evaluate shared controls once per frame. For example, a sum/difference transform reads both channels before either write:

```rust,ignore
block.try_map_stereo(|_, [l, r]| Ok([l + r, l - r]))
```

Use `with_channels` for active sidechains and other custom routing. The stereo transform rejects those layouts even if a sidechain is silent.

## Parameters and state

For fixed float metadata, declare a `FloatSpec` once. Build the descriptor during schema construction, then resolve a handle against the current store during setup:

```rust,ignore
const GAIN: FloatSpec = FloatSpec::new("gain", "Gain", 0., 1., 1.);
// In activate:
let processor = GainProcessor(GAIN.resolve(parameters)?);
// In the direct caller, before processing:
let index = GAIN.resolve(runtime.parameters())?.index();
```

`descriptor()?` validates metadata and returns an ordinary descriptor for further customization. `resolve` checks the stable key and float type, not equality of metadata. It uses the bound domain and mapping. Never resolve names in the processing loop or carry indices between schema generations. Keep `ParameterDescriptor::float` for dynamic names and keys.

Persistent identity uses stable parameter keys. Dense `ParameterIndex` values are schema-local realtime projections and are never serialized.

Processing distinguishes:

1. durable/base parameter state;
2. automation trajectory for the block;
3. modulation;
4. effective DSP value after product policy.

Resolve typed handles during activation with `parameters.float_parameter("gain")?`, `integer_parameter`, `boolean_parameter`, or `choice_parameter`, and store those handles in the processor. `handle.value(block.parameters())` reads the consumed base value without enum matching. `handle.cursor(block)?` follows the correctly typed trajectory; for floats it also composes opted-in global modulation with the consumed baseline and clamps to the declared domain. `FloatParameter::base_cursor` explicitly requests automation without modulation. Clone a freshly constructed cursor for each independent channel traversal. For linked frame-major DSP with common controls, construct one cursor bundle per block, evaluate it once per frame, and reuse the effective values across channels: clones do not share event scanning or evaluation work. The [useful-DSP cost proof](validation.md#realtime-allocation-and-performance) measures this distinction; it does not prescribe one traversal order for every kernel.

Handles, like dense indices, belong to their resolving schema; they are not portable identities or cross-schema tokens. Raw indices and tagged process values remain available for adapters and dynamic routing. Declare `.with_global_modulation()?` to opt in; per-note and non-float modulation are unsupported, not silently approximated.

Complete semantic state derives component identity/version from `ComponentSchema`. Runtime save/load has one identity authority:

```rust,ignore
let bytes = runtime.encode_state(limits)?;
runtime.apply_state_bytes(&component, &bytes, limits)?;
```

`Component` supplies custom defaults, custom-state validation, and registered adjacent migrations; the default policy rejects custom fields. Descriptors own independently valid parameter domains and defaults. Loads are complete replacements, not merges with defaults/live state. Custom fields remain semantic entries rather than arbitrary Rust-layout serialization.

The runtime alone exports/applies complete instance state. `ParameterStore` remains a typed control-value store with no independent persistence/patch API. Use `StateDocument::component_id()` / `schema_version()` to inspect documents and `StateIdentity::schema_version()` to inspect the declared target. `StateEntry::parameter` and `parameter_key` own the reserved parameter namespace for adapters and document tooling.

Match `StateExportError` for export construction/encoding, `StateValidationError` for complete document admission, and `StateLoadError::{Decode, Migration, Validation}` for byte loads. Validation exposes identity, parameter completeness/domain, and component-policy evidence directly rather than through parameter-state wrapper layers; nested concrete failures remain available through `Error::source`.

An accepted active custom-state replacement freezes the pre-load DSP base/modulation controls and withholds trajectories until reactivation; base automation is discarded, while modulation updates only the desired external signal; desired replacement state remains saveable. Keep dependent values together in custom state and use complete loads for coupled non-realtime edits. Direct parameter edits and automation enforce independently valid descriptor domains; custom validation cannot narrow their combinations. Activation rechecks custom policy and prepares resources, and processors must handle legal effective controls safely until replacement. See [state validity](parameters-state.md#state-validity-closure).

Attach a prepared, value-comparable `FloatMapping` for a custom float taper and an independent `ParameterControlPolicy` for text:

```rust,ignore
let trim = ParameterDescriptor::float("trim", "Trim", 0.0, 1.0, 0.5)?
    .with_float_mapping(TrimMapping)?
    .with_control_policy(TrimControl { precision: 1 })?;
let plain = trim.normalized_to_value(0.5)?; // Float(0.25)
let mut text = String::new();
trim.format_value(&plain, &mut text)?; // "25.0 %"
```

[TrimMapping and TrimControl](../../examples/clap-conformance/dsp/src/trim_control.rs) are the executable configurations; [parameters/state](parameters-state.md#control-mapping-and-presentation) owns validation, rounding, configuration equality and deployment limits. Prepared forward mapping has an author-enforced realtime contract; inverse conversion and text policy remain non-realtime. CLAP shares policy text, not an arbitrary host-knob normalized taper.

Use `runtime.parameters_mut().set_normalized(key, coordinate)` for scalar control edits. Its dense `set_normalized_index` counterpart validates and replaces plain base plus exact coordinate without framework allocation. `normalized_coordinate(index)` reads retained provenance; non-realtime `normalized_value(index)` prefers that coordinate over a representative inverse. [Scalar provenance](parameters-state.md#normalized-scalar-provenance) defines invalidation and lifecycle behavior. Scalar mutation is immediate base admission, not timed completion. For sample-timed input, `ParameterEvent::normalized_set(offset, index, n)` explicitly seeds a source coordinate; `normalized_linear` interpolates coordinates before mapping to plain base. The typed float cursor handles both plain and normalized points. After a plain edit or state load, an unknown source anchor must be reseeded explicitly; never invoke inverse presentation conversion on the callback. The same event budget, successful-DSP/tail completion and resource gate apply. These APIs do not add gestures or host notification.

## Notes, MIDI, and output

Declare stable event-port keys and `EventDialect::Notes` in the schema. Resolve dense indices at setup; CLAP additionally requires explicit `ClapNotePort` IDs, one supported preferred dialect, and input/output attempt bounds. `ProcessContext::ordered_events()` exposes a source-defined mixed order only when supplied, otherwise returning `None`.

Declare `EventDialect::Midi1` for opaque three-byte MIDI and borrowed SysEx. Supply `MidiEventLimits` for count and aggregate payload bounds; CLAP declares corresponding input/output constants. A callback-local `MidiEventSource` can expose host payloads without storing borrowed slices in activation scratch. Declare `EventDialect::Ump` for `MidiMessage::Ump([u32; 4])`: preserve numeric words, including unused storage, without packet parsing or conversion. Both dialects share MIDI event/attempt capacity; UMP uses no SysEx-byte budget. Each message requires its own declared port capability. The [MIDI probe](../../examples/clap-midi-probe/src/lib.rs) demonstrates zero-audio, mixed-dialect processing and order-sensitive routing.

`ProcessBlock::try_push_note_event` and `try_push_midi_event` forward to one borrowed `EventSink`, with a shared successful-output order, bounded per-family attempts, and explicit rejection. SysEx byte attempts are charged without refund. Voice-end feedback uses the original input address, not an output port. Propagate essential failure with `?` from `Process::process`; the runtime does not complete parameter/modulation endpoints or tail metadata on error, and deployments need not resume the failed run. [Events/transport](events-transport.md) owns the detailed contract; the [note probe](../../examples/clap-note-probe/src/lib.rs) is the executable CLAP example.

## Sample representation

Use one `Processor` for the lifecycle. Implement only the `Process<S>` precisions you support. For a dual-precision gain, share the channel loop and choose when to round the coefficient in each implementation:

```rust
impl GainProcessor {
    fn apply<S: Copy + std::ops::Mul<Output = S>>(
        &self,
        block: &mut ProcessBlock<'_, S>,
        coefficient: impl Fn(f64) -> S,
    ) -> Result<(), ProcessError> {
        let mut gain = self.0.cursor(block)?;
        block.try_map_stereo(|offset, frame| {
            let amount = coefficient(gain.value_at(offset)?);
            Ok(frame.map(|sample| sample * amount))
        })
    }
}
```

In `Process<f32>::process`, call `self.apply(block, |value| value as f32)` for this bounded gain. In `Process<f64>::process`, call `self.apply(block, std::convert::identity)`. The first rounds the coefficient **before** multiplication. Computing the product in f64 and rounding it afterward can change the output by a sample value's last bit. Choose the policy for your algorithm.

The [main-only gain test](../../crates/chassis-clap/tests/host_main_only.rs) runs both through direct buffers and `SingleComponentEntry<Gain, F32AndF64>`. For an effect that needs precision-specific arithmetic beyond coefficient conversion, the [conformance processor](../../examples/clap-conformance/dsp/src/lib.rs) passes a sample operation into the shared loop instead.

## Activation resources and latency

In a direct embedding, a processor with a transient, activation-compatible table or kernel can use `PreparedSlot<R>`. Implement `PreparedProcessor` to expose the slot and check compatibility during staging, and call `slot.for_block(block)` at the start of ordinary DSP. The embedding uses `begin_preparation`, returns an owned result from its control thread or worker to `stage_prepared`, and drains `take_unused_prepared` off-callback. Offline rendering waits for the chosen result before processing. See the runnable [table fixture](../../crates/chassis-runtime/tests/support/live_table.rs) (`cargo test -p chassis-runtime --test realtime_alloc live_table`) and the [lifetime contract](runtime-services.md#direct-embedding-one-transient-prepared-slot). This transient slot is not a persisted state authority.

For live replacement of a **persisted** resource in a direct embedding, implement `PreparedStateProcessor`. Start with `begin_state_preparation`, prepare from the request's validated custom entries, and call `complete` off audio. Borrow the resulting packet for `process_source_with_prepared_state`. Check `is_adopted` separately from the process result: a DSP error can follow a successful swap. Reclaim the packet off audio. The [persisted table fixture](../../crates/chassis-runtime/tests/support/persisted_table.rs) shows the full path; CLAP and incompatible changes still use reactivation.

Lookahead, convolution, oversampling, models, FFT plans, resamplers, scratch storage, and similar resources are created/prepared before realtime processing and owned by the active processor or another explicit activation-scoped owner.

`Processor::latency()` reports the DSP fact established by that activation. `InstanceRuntime` snapshots it. If controls require resources with a different latency, the active processor remains valid and requests replacement/restart rather than mutating the latency contract underneath a graph/host.

Do not create generic lookahead/oversampling/model wrappers merely to make the framework appear broad. Add helpers when several materially different processors demonstrate the same lifecycle/resource pattern.

`Processor::tail()` reports a conservative `TailLength` including latency-delayed output; the runtime caches completed results. Mark a unique Boolean descriptor with `.with_bypass()?` and consume stepped controls through `boolean_cursor`; product DSP owns bypass routing, latency/tail preservation, and transitions. [Runtime services](runtime-services.md) owns both contracts.

## Smoothing, modulation, and gestures

Explicit host/application ramps are reproduced without automatic extra smoothing. Smoothing is DSP policy; reusable ramp/smoother utilities may live in the DSP utility layer without changing automation semantics.

Global additive float modulation shares the ordered parameter-control stream but not durable base storage. Held amounts survive reset, reactivation, and state load, and are excluded from save. [Parameters/state](parameters-state.md#global-additive-float-modulation) owns the domain, combination, lifecycle, and custom-resource transition contract. Native note expression is a separate supported capability; it does not enable per-note parameter modulation.

Use `InstanceRuntime::controls()` for headless local begin/change/end or discrete edits, and explicit external ingress. It returns notification effects after scalar application, not a host delivery receipt. `control_observation` reads latest desired base/provenance without emitting intent. The embedding serializes operations and ordered effect delivery; this is not a cross-thread endpoint. [Parameters/state](parameters-state.md#product-originated-edits-and-modulation) owns token lifetime, stale-but-closable gestures on load, echo suppression and delivery obligations. No API exposes unrestricted mutable processor access.

## CLAP product controller

Select an optional controller separately from component semantics and sample precision:

```rust,ignore
use chassis_clap::{ClapController, ClapControls, F32AndF64, SingleComponentEntry, clack_export_entry};

// MyExport implements ClapExport with type Component = MyComponent.
struct MyController;

impl ClapController<MyComponent> for MyController {
    type InitError = std::convert::Infallible;
    const MAX_PENDING_NOTIFICATIONS: u32 = 3;

    fn new(_: &MyComponent) -> Result<Self, Self::InitError> {
        Ok(Self)
    }

    fn on_main_thread(&mut self, controls: &mut ClapControls<'_>) {
        // Service pending product intent here.
    }
}

clack_export_entry!(SingleComponentEntry<MyExport, F32AndF64, MyController>);
```

The first entry argument is the export, not the component. The controller implements `ClapController` for that export's component. For fallible setup, choose a product `InitError: std::error::Error + 'static`. The adapter converts it on the main thread and fails initialization before requesting service. No direct Clack dependency is needed. Construction is once per instance, not per activation; the scoped context cannot escape or move to a worker. The default third argument is `NoController`, which provisions no controller/gesture/outbox storage. An enabled controller needs capacity at least three and a positive delivery bound. `MAX_DELIVERIES_PER_CALLBACK` defaults to `MAX_PENDING_NOTIFICATIONS`.

In the callback, resolve a stable key with `parameter_index`, read `observe`, and submit `begin` / `change` / `end` or a discrete `edit`. Use core `ControlValue::{Plain, Normalized}` and retain opaque tokens in controller-owned state. Success accepts canonical desired state and ordered history, not host receipt. Handle `Full` and `Busy` without losing pending product intent; `request_callback` asks for a future main-thread turn, not a deadline. `HostUnavailable`, invalid values/tokens and terminal instance faults are explicit errors. End/`close` use reserved closure credits, including after a successful load has made a token stale. Never deliver duplicate core notification effects yourself.

Do not unconditionally resubmit the same edit on every callback: callbacks also service refused output and deferred work. Track whether product intent has already been accepted. The host must continue main-thread and flush/process service and accept output for delivery to finish. This capability creates no GUI, worker, timer or cross-thread command endpoint, and DSP cannot invoke it.

Run the [public-entry controller fixture](../../crates/chassis-clap/tests/host_product_controls.rs) with `cargo test -p chassis-clap --test host_product_controls --locked`. Its product-owned scripts retain tokens and drive real stopped/active CLAP callbacks, refusal, replacement, reentry and f32/f64 audio. [Parameters/state](parameters-state.md#bounded-clap-product-controls) owns reservations, supersession, load/output serialization and failure behavior.

## Control and optional editor boundary

Typed gestures, control origins, observation and bounded telemetry are shared core concerns and can be exercised without a window system. They must not expose unrestricted mutable processor access.

Native editor attachment, resize/scaling/focus, toolkit integration and editor teardown/recreation are possible later extensions, not initial-core requirements or accepted maintenance commitments. If selected, they must preserve the same control authority and permit processing without an editor. Product visual design, a widget toolkit, and a graphics/video engine remain outside the core.

## Embedding boundary

The core must remain usable without a stereo-plugin assumption. Its explicit paths support custom/multiple I/O configurations, event-only components, multibus/multi-output processing, opaque MIDI/SysEx/UMP, custom semantic state/migrations, and product-prepared activation resources.

A caller can analyze a whole input, compute an envelope and then render sequentially. Use the actual frame count for both event validation and channel slices, including a short final block. Translate source positions to local offsets; for any ramp (`Linear` or `NormalizedLinear`) crossing a block boundary, supply the offset-zero value in the next block rather than assuming the previous block's last sample is the next block's first sample. Normalized ramps also require known [source provenance](parameters-state.md#trajectory-portability-before-stabilization) after a plain edit or state load. See the [runnable offline edit](../../examples/clap-conformance/dsp/examples/offline_edit.rs) and [trim comparison](validation.md#cross-format-differential-gate).

A saved preset does not resume a delay line. To capture pending output, keep the same activation and process silence according to the [tail contract](runtime-services.md#tail). Decide separately how much latency to trim and when to stop. For a pure delay of N samples with a tail of N, feeding N silent samples and dropping the first N output samples preserves the original length. An infinite tail needs a caller-defined cutoff.

For a [latency-changing edit](validation.md#offline-edit-and-stateful-chain-at-7ec480b), prepare a new instance and its dry compensation before retiring the current pair. If preparation fails, keep processing the old pair. When replacing an instance, explicitly carry the controls you need, including held modulation and known normalized coordinates. End old gestures on their original instance. This policy resets history; it differs from stopping and reactivating the same instance, which retains instance-bound controls but cannot keep the old activation running during preparation.

[The linked/composed workload](../../crates/chassis-runtime/tests/support/linked_composition.rs), run by the core allocation fixture, exercises the public runtime with simultaneous stereo and sidechain views, typed sample-positioned width/trim/modulation, and two independent instances connected through caller-owned intermediate buffers. It checks hand-derived audio, state isolation, untouched inputs, and zero callback allocations/deallocations over 1,000 chained blocks, with teardown outside the counted callbacks. This proof covers separate-buffer `f64` embedding; it is not a graph implementation, a CLAP deployment of that DSP, or a timing comparison.

Embedding does not relax memory safety, realtime bounds, schema/state authority, or compatibility identity.

## Convenience API rule

Do not add derives/builders/macros merely because explicit declarations are verbose during pre-alpha refactoring.

A convenience earns promotion when:

- the underlying semantics are stable;
- it removes repeated mechanical work across different component classes;
- it does not hide timing/allocation/lifecycle behavior;
- authors can still reach the explicit lower-level model.

Plugin/effect conveniences should be excellent, but they are facades over the neutral component/runtime model rather than the model itself.

The heterogeneous fixtures establish that the explicit model can express these workloads. They do not establish that authoring them is straightforward. Compare repeated setup and routing work in the [caller sketches](effect-authoring.md#five-caller-sketches) before promoting any helper.

## Build and package a CLAP plug-in

Start with [your first stereo CLAP effect](../../examples/stereo-gain/README.md). It separates the single-file gain into a runtime-only component, a direct program and a CLAP export. The component adds `Process<f32>` alongside `Process<f64>` for `F32AndF64`. The export maps each parameter key to a stable CLAP ID.

For a direct/export comparison, query the plug-in's audio ports before allocating buffers. The main-only gain needs no sidechain. The default sidechain-capable export advertises two stereo inputs (main and sidechain) and one stereo output. Unlike `process_stereo_in_place`, a CLAP host must supply the advertised sidechain buffers even if this effect ignores them. Supply silence for an unused sidechain. Match the sample rate, precision, starting state and event offsets, then compare the samples before and after saving and reopening each instance. A validator pass does not compare the two renders.

### Larger conformance example

To build the trim/bypass example outside the Chassis workspace, copy the [export's `src/`](../../examples/clap-conformance/src) and the [DSP crate's `dsp/src/` and `dsp/examples/`](../../examples/clap-conformance/dsp) from one commit into a separate directory. Use independent manifests instead of copying the workspace-inherited ones. Replace `<commit SHA>` with that full commit hash in both files.

`dsp/Cargo.toml`:

```toml
[package]
name = "chassis-conformance-dsp"
version = "0.0.0"
edition = "2024"

[dependencies]
chassis-runtime = { git = "https://github.com/nijaru/chassis", rev = "<commit SHA>" }
```

`Cargo.toml`:

```toml
[package]
name = "my-effect"
version = "0.0.0"
edition = "2024"

[lib]
crate-type = ["cdylib"]

[dependencies]
chassis-clap = { git = "https://github.com/nijaru/chassis", rev = "<commit SHA>" }
chassis-conformance-dsp = { path = "dsp" }
```

To run the direct DSP example without CLAP, generate its lockfile and run from that Cargo root:

```sh
cargo generate-lockfile --manifest-path dsp/Cargo.toml
cargo run --release --locked --manifest-path dsp/Cargo.toml --example embed
```

For the plug-in, run `cargo generate-lockfile` from the outer directory. Keep both lockfiles if you build both roots. Build for the DAW host's OS and architecture. From the outer directory, stage the macOS bundle with the packager from your pinned Chassis checkout and Python 3.10 or newer:

```sh
cargo build --release --locked
python3 /path/to/chassis/tools/package-clap.py \
  target/release/libmy_effect.dylib target/release/MyEffect.clap \
  --bundle-id org.nijaru.chassis.conformance --name "Chassis Conformance" --version 0.0.0
```

On Linux use `target/release/libmy_effect.so`. On Windows use `target/release/my_effect.dll` and invoke Python as `python` if needed. The packager wraps the native macOS executable in a bundle; on Linux and Windows it stages a single file named `.clap`. It does not install, sign, or notarize anything. Use a staging path, not a bundle your DAW currently has loaded. When adapting the example into a product, give its component schema and CLAP descriptor their own stable identities; choose a stable macOS bundle identifier for `--bundle-id`. The example uses `org.nijaru.chassis.conformance` for the bundle and `com.nijaru.chassis.conformance` for the CLAP descriptor. The packager does not change the descriptor.

Run `clap-validator validate target/release/MyEffect.clap`, then scan a copy in the intended DAW. A successful build or validator run cannot substitute for that scan and a render/save/reopen check.

## Tooling direction

Maintain the current export packaging and conformance tools as the core evolves. Further authoring/release tooling needs its own usefulness and maintenance decision; a product-discovery system, installer, signing/notarization pipeline, or template generator is not an initial-core gate.

Keep build/release concerns out of runtime proc macros and application/DAW project semantics outside Chassis.
