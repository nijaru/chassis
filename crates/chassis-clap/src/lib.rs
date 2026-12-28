//! Initial CLAP deployment adapter for Chassis.
//!
//! This adapter projects explicit stable audio/parameter IDs and coherent
//! parameter/custom state into CLAP. Process-time audio is driven by the validated
//! setup mapping rather than a hard-coded stereo buffer shape. The audio path
//! supports f32 exports and explicit f64-capable exports, native note/expression
//! ports, opaque MIDI 1/SysEx and MIDI 2/UMP, and bounded shared event output
//! including native voice-lifetime feedback.
//!
//! Implement [`ClapExport`] for the deployment, then export a
//! [`SingleComponentEntry`] with [`clack_export_entry!`]. Its optional third
//! argument implements [`ClapController`] for the export's component.
//! These authoring paths need no direct Clack dependency.

mod audio;
mod controls;
mod descriptor;
mod event_ports;
mod input_events;
// SysEx loans and immediate egress are contained at this FFI boundary.
#[allow(unsafe_code)]
mod midi;
mod notes;
mod output_events;
mod parameters;
mod process_audio;
mod raw_audio;
mod tail;
mod transport;

use core::{marker::PhantomData, num::NonZeroU32};
use std::{
    cell::{Cell, RefCell},
    io::{Read as _, Write as _},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    vec::Vec,
};

use audio::{ClapAudioConfiguration, ClapProcessSlot};
use chassis_runtime::midi::{MidiEventLimits, MidiEvents};
use chassis_runtime::{
    audio::AudioPortDirection,
    automation::ParameterEvents,
    events::NoteEvents,
    process::{ProcessConfig, ProcessContext, ProcessMode},
    runtime::{BoundComponent, Component, InstanceRuntime, Process as ChassisProcess, Processor},
    state::StateLimits,
};
use clack_extensions::{
    audio_ports::{AudioPortInfoWriter, PluginAudioPorts, PluginAudioPortsImpl},
    latency::{HostLatency, PluginLatency, PluginLatencyImpl},
    note_ports::{NotePortInfoWriter, PluginNotePorts, PluginNotePortsImpl},
    params::{
        HostParams, ParamDisplayWriter, ParamInfo, ParamRescanFlags, PluginAudioProcessorParams,
        PluginMainThreadParams, PluginParams,
    },
    render::{PluginRender, PluginRenderImpl, RenderMode},
    state::{PluginState, PluginStateImpl},
    tail::HostTail,
};
use clack_plugin::{
    entry::prelude::{
        Entry, EntryFactories, EntryLoadError, HostInfo, PluginFactoryImpl, PluginFactoryWrapper,
        PluginInstance,
    },
    events::io::{InputEvents, OutputEvents},
    prelude::{
        Audio, ClapId, Events, HostAudioProcessorHandle, HostMainThreadHandle, HostSharedHandle,
        Plugin, PluginAudioConfiguration, PluginAudioProcessor, PluginDescriptor, PluginError,
        PluginExtensions, PluginMainThread, PluginShared, Process as ClapProcess, ProcessStatus,
    },
    stream::{InputStream, OutputStream},
    utils::Cookie,
};
use event_ports::ClapEventPorts;
use input_events::InputScratch;
use midi::ClapMidiInput;
use output_events::ClapEventOutput;
use parameters::{
    ClapStateProjection, ControlSnapshot, ParameterGeneration, ParameterSyncError,
    StateProjectionError,
};
use process_audio::{ClapBufferSource, ClapSample, ClapSamplePrecision, sample_precision};

/// Explicit CLAP audio-port projection metadata.
pub use audio::{ClapAudioPort, DEFAULT_CLAP_AUDIO_PORTS, STEREO_MAIN_AUDIO_PORTS};
/// Re-export of Clack's CLAP entry macro for Chassis export crates.
pub use clack_plugin::clack_export_entry;
pub use controls::{ClapControlError, ClapController, ClapControls, NoController};
use controls::{ControlOutbox, ControllerState};
/// Author-supplied CLAP export metadata.
pub use descriptor::ClapDescriptor;
/// Explicit CLAP event-port identity and preferred-dialect projection.
pub use event_ports::ClapNotePort;

/// CLAP deployment of a Chassis component, independent of its definition.
///
/// The projection supports mapped audio, native notes/expression, opaque MIDI
/// 1/SysEx, opaque MIDI 2/UMP words, and complete semantic state. Unsupported
/// event dialects are rejected at setup.
///
/// Parameter and audio-port IDs are explicit because stable Chassis keys cannot
/// be silently hashed or assigned from declaration order without creating a
/// persistence compatibility hazard. Audio layouts and in-place relationships
/// are validated at setup and projected into an allocation-free process plan.
pub trait ClapExport: 'static {
    /// Format-independent component definition, which may come from another crate.
    /// Only its active processor must be `Send` for CLAP deployment.
    type Component: Component + 'static;

    /// Construct one definition on the main thread during CLAP initialization.
    fn create_component() -> Self::Component;

    /// Coherent CLAP export identity, classification, and product metadata.
    const CLAP_DESCRIPTOR: ClapDescriptor;

    /// Stable CLAP audio-port IDs and layouts keyed by canonical Chassis port key.
    ///
    /// The default projects conventional stereo main input/output plus an
    /// optional stereo sidechain. Use [`STEREO_MAIN_AUDIO_PORTS`] for main-only
    /// stereo. Products may provide another mapping accepted
    /// by their Chassis audio-port schema. Reciprocal in-place pairs are aligned
    /// into one safe CLAP process slot when the dense host layout permits it;
    /// unrelated ports sharing an index remain semantically independent.
    const CLAP_AUDIO_PORTS: &'static [ClapAudioPort] = &DEFAULT_CLAP_AUDIO_PORTS;

    /// Stable CLAP parameter IDs keyed by canonical Chassis parameter key.
    ///
    /// The mapping must contain exactly one entry for every parameter in the
    /// component [`ComponentSchema`](chassis_runtime::schema::ComponentSchema). Float, integer, boolean, and
    /// choice descriptors are projected; choices use their stepped plain index
    /// for CLAP while Chassis retains stable semantic option identity in state.
    const CLAP_PARAMETER_IDS: &'static [(&'static str, u32)] = &[];

    /// Stable CLAP note-port IDs keyed by canonical component event-port key.
    ///
    /// Every event port requires one mapping with an explicit supported preference.
    /// Native notes, MIDI 1/SysEx, and MIDI 2/UMP are preserved without conversion.
    const CLAP_NOTE_PORTS: &'static [ClapNotePort] = &[];

    /// Maximum native note/expression input records accepted per callback.
    const CLAP_MAX_NOTE_EVENTS: u32 = 0;

    /// Maximum native-note output attempts, including rejected pushes, per callback.
    ///
    /// Voice-end feedback refers to an input port and does not require an output
    /// port. Products own failure/retry policy within this bound.
    const CLAP_MAX_OUTPUT_NOTE_EVENTS: u32 = 0;

    /// Maximum combined MIDI 1/SysEx and MIDI 2/UMP input records per callback.
    const CLAP_MAX_MIDI_EVENTS: u32 = 0;

    /// Maximum aggregate input `SysEx` bytes per callback.
    const CLAP_MAX_INPUT_SYSEX_BYTES: u32 = 0;

    /// Maximum MIDI output attempts, including rejected pushes, per callback.
    const CLAP_MAX_OUTPUT_MIDI_EVENTS: u32 = 0;

    /// Maximum aggregate attempted output `SysEx` bytes per callback.
    const CLAP_MAX_OUTPUT_SYSEX_BYTES: u32 = 0;

    /// Maximum number of known CLAP parameter value events accepted per block.
    ///
    /// This is an explicit product/deployment bound. Zero is correct for a
    /// component that has no parameter projection.
    const CLAP_MAX_PARAMETER_EVENTS: u32 = 0;

    /// Maximum total input events inspected by process or parameter flush.
    ///
    /// Includes unknown events and IDs, independently of normalized parameter
    /// capacity. Process rejects oversized batches; flush ignores the complete
    /// batch because CLAP provides no failure return for that callback.
    const CLAP_MAX_INPUT_EVENTS: u32 = 1024;
}

/// Precision capability marker for a CLAP export that accepts only f32 audio.
pub struct F32Only;

/// Precision capability marker for a CLAP export that accepts f32 and f64 audio.
pub struct F32AndF64;

/// Clack plugin marker that exports one [`ClapExport`] through Chassis.
struct ChassisPlugin<E, M, D>(PhantomData<fn() -> (E, M)>, PhantomData<fn() -> D>);

/// Single-plugin CLAP entry for a [`ClapExport`].
///
/// Defaults to [`F32Only`]; use [`F32AndF64`] for a dual-precision export.
pub struct SingleComponentEntry<E, M = F32Only, D = NoController> {
    factory: PluginFactoryWrapper<ComponentFactory<E, M, D>>,
}

type ExportProcessor<E> = <<E as ClapExport>::Component as Component>::Processor;

struct ComponentFactory<E, M, D> {
    descriptor: PluginDescriptor,
    marker: PhantomData<ChassisPlugin<E, M, D>>,
}

trait Precision {
    const F64: bool;
}

impl Precision for F32Only {
    const F64: bool = false;
}

impl Precision for F32AndF64 {
    const F64: bool = true;
}

fn single_entry<E: ClapExport, M, D>() -> SingleComponentEntry<E, M, D>
where
    ComponentFactory<E, M, D>: PluginFactoryImpl,
{
    SingleComponentEntry {
        factory: PluginFactoryWrapper::new(ComponentFactory {
            descriptor: E::CLAP_DESCRIPTOR.into_plugin_descriptor(),
            marker: PhantomData,
        }),
    }
}

// Expose the processor requirements, not the private Clack domain types.
impl<E, D> Entry for SingleComponentEntry<E, F32Only, D>
where
    E: ClapExport,
    D: ClapController<E::Component>,
    <E::Component as Component>::Processor: ChassisProcess<f32> + Send + 'static,
{
    fn new(_: Option<&std::ffi::CStr>) -> Result<Self, EntryLoadError> {
        Ok(single_entry())
    }

    fn declare_factories<'a>(&'a self, builder: &mut EntryFactories<'a>) {
        builder.register_factory(&self.factory);
    }
}

impl<E, D> Entry for SingleComponentEntry<E, F32AndF64, D>
where
    E: ClapExport,
    D: ClapController<E::Component>,
    <E::Component as Component>::Processor:
        ChassisProcess<f32> + ChassisProcess<f64> + Send + 'static,
{
    fn new(_: Option<&std::ffi::CStr>) -> Result<Self, EntryLoadError> {
        Ok(single_entry())
    }

    fn declare_factories<'a>(&'a self, builder: &mut EntryFactories<'a>) {
        builder.register_factory(&self.factory);
    }
}

impl<E, M, D> PluginFactoryImpl for ComponentFactory<E, M, D>
where
    E: ClapExport,
    M: Precision + 'static,
    D: ClapController<E::Component> + 'static,
    ChassisPlugin<E, M, D>:
        for<'a> Plugin<Shared<'a> = ChassisShared, MainThread<'a> = ChassisMainThread<'a, E, D>>,
{
    fn plugin_count(&self) -> u32 {
        1
    }

    fn plugin_descriptor(&self, index: u32) -> Option<&PluginDescriptor> {
        (index == 0).then_some(&self.descriptor)
    }

    fn create_plugin<'a>(
        &'a self,
        host: HostInfo<'a>,
        plugin_id: &std::ffi::CStr,
    ) -> Option<PluginInstance<'a>> {
        if self.descriptor.id()? != plugin_id {
            return None;
        }
        // Clack runs this initializer in plugin.init on the main thread.
        // Only projections become shared; the definition need not be Send.
        Some(PluginInstance::new_with_initializer::<
            ChassisPlugin<E, M, D>,
            _,
        >(host, &self.descriptor, |host| {
            let component =
                BoundComponent::new(E::create_component()).map_err(PluginError::from)?;
            let shared = new_shared::<E, D>(&component)?;
            Ok((shared, move |shared: &'a ChassisShared| {
                new_main_thread::<E, D>(component, shared, M::F64, host)
            }))
        }))
    }
}

#[derive(Default)]
struct RenderState {
    offline: AtomicBool,
}

impl RenderState {
    fn set(&self, mode: RenderMode) {
        self.offline
            .store(matches!(mode, RenderMode::Offline), Ordering::Release);
    }

    fn process_mode(&self) -> ProcessMode {
        if self.offline.load(Ordering::Acquire) {
            ProcessMode::Offline
        } else {
            ProcessMode::Realtime
        }
    }
}

/// Thread-safe adapter state shared across CLAP domains.
///
/// Complete desired-state publication and the ephemeral host render projection
/// have independent synchronization paths. The audio-domain [`InstanceRuntime`]
/// retains the activation's custom state/resources until reactivation and only
/// synchronizes scalars while that resource epoch matches. It never adopts large
/// replacement payloads on the callback.
struct ChassisShared {
    parameters: Arc<ClapStateProjection>,
    notes: Arc<ClapEventPorts>,
    render: Arc<RenderState>,
    // A completed scalar only: relaxed loads publish no associated payload.
    tail: AtomicU32,
    tail_notification_pending: AtomicBool,
    // Never rearm on activation: a persistent DSP failure must not drive a
    // host that honors every request into a restart loop.
    failure_restart_sent: AtomicBool,
    outbox: Option<Arc<ControlOutbox>>,
}

impl PluginShared<'_> for ChassisShared {}

impl ChassisShared {
    fn report_audio_publication_fault(&self, host: HostSharedHandle<'_>) {
        if self.parameters.check_healthy().is_err() {
            if let Some(outbox) = &self.outbox {
                // Live gestures retain End debt even after all records drained.
                outbox.request_callback(host);
            }
            host.request_restart();
        }
    }
}

/// Main-thread owner of the format-independent Chassis component definition.
struct ChassisMainThread<'host, E: ClapExport, D> {
    component: BoundComponent<E::Component>,
    audio: ClapAudioConfiguration,
    notes: Arc<ClapEventPorts>,
    shared: Arc<ClapStateProjection>,
    render: Arc<RenderState>,
    latency: AtomicU32,
    host: HostMainThreadHandle<'host>,
    host_params: Option<HostParams>,
    outbox: Option<Arc<ControlOutbox>>,
    controller: Option<RefCell<ControllerState<D>>>,
    controller_deferred: Cell<bool>,
}

/// CLAP audio-thread wrapper around an activated Chassis instance runtime.
struct ChassisAudioProcessor<'a, P, M>
where
    P: Processor,
{
    runtime: InstanceRuntime<P>,
    host: HostAudioProcessorHandle<'a>,
    restart_sent: bool,
    host_tail: Option<HostTail>,
    shared: &'a ChassisShared,
    input: InputScratch,
    control_values: Vec<ControlSnapshot>,
    changed_parameters: Vec<bool>,
    parameter_generation: Option<ParameterGeneration>,
    activation_custom_generation: u64,
    custom_state_pending: bool,
    process_slots: Vec<ClapProcessSlot>,
    audio_scratch: raw_audio::AudioScratch,
    _precision: PhantomData<fn() -> M>,
}

impl<E, D> Plugin for ChassisPlugin<E, F32Only, D>
where
    E: ClapExport,
    D: ClapController<E::Component>,
    ExportProcessor<E>: ChassisProcess<f32> + Send + 'static,
{
    type AudioProcessor<'a> = ChassisAudioProcessor<'a, ExportProcessor<E>, F32Only>;
    type Shared<'a> = ChassisShared;
    type MainThread<'a> = ChassisMainThread<'a, E, D>;

    fn declare_extensions(builder: &mut PluginExtensions<Self>, shared: Option<&Self::Shared<'_>>) {
        builder.register::<PluginAudioPorts>();
        if shared.is_none_or(|shared| !shared.notes.is_empty()) {
            builder.register::<PluginNotePorts>();
        }
        builder.register::<PluginLatency>();
        builder.register::<tail::PluginTailSnapshot>();
        if shared.is_none_or(|shared| shared.parameters.len() != 0) {
            builder.register::<PluginParams>();
        }
        builder.register::<PluginRender>();
        builder.register::<PluginState>();
    }
}

impl<E, D> Plugin for ChassisPlugin<E, F32AndF64, D>
where
    E: ClapExport,
    D: ClapController<E::Component>,
    ExportProcessor<E>: ChassisProcess<f32> + ChassisProcess<f64> + Send + 'static,
{
    type AudioProcessor<'a> = ChassisAudioProcessor<'a, ExportProcessor<E>, F32AndF64>;
    type Shared<'a> = ChassisShared;
    type MainThread<'a> = ChassisMainThread<'a, E, D>;

    fn declare_extensions(builder: &mut PluginExtensions<Self>, shared: Option<&Self::Shared<'_>>) {
        builder.register::<PluginAudioPorts>();
        if shared.is_none_or(|shared| !shared.notes.is_empty()) {
            builder.register::<PluginNotePorts>();
        }
        builder.register::<PluginLatency>();
        builder.register::<tail::PluginTailSnapshot>();
        if shared.is_none_or(|shared| shared.parameters.len() != 0) {
            builder.register::<PluginParams>();
        }
        builder.register::<PluginRender>();
        builder.register::<PluginState>();
    }
}

fn projected_runtime<C: Component>(
    component: &BoundComponent<C>,
    shared: &ChassisShared,
) -> Result<(InstanceRuntime<C::Processor>, u64), PluginError> {
    shared.parameters.check_healthy().map_err(sync_error)?;
    let (custom, custom_generation) = shared
        .parameters
        .activation_custom()
        .map_err(|error| state_error(&error))?;
    let mut runtime = component
        .instantiate_with_custom(custom)
        .map_err(PluginError::from)?;
    let mut controls = vec![ControlSnapshot::plain(0.0); shared.parameters.len()];
    if shared
        .parameters
        .sync_into(
            runtime.parameters_mut(),
            &mut controls,
            None,
            custom_generation,
        )
        .map_err(sync_error)?
        .is_none()
    {
        return Err(PluginError::Message(
            "CLAP activation could not capture desired controls",
        ));
    }
    shared
        .parameters
        .modulation
        .sync_into(&mut runtime)
        .map_err(|_| PluginError::Message("Invalid CLAP modulation projection"))?;
    Ok((runtime, custom_generation))
}

fn new_shared<E, D>(component: &BoundComponent<E::Component>) -> Result<ChassisShared, PluginError>
where
    E: ClapExport,
    D: ClapController<E::Component>,
{
    let schema = component.schema();

    let notes =
        ClapEventPorts::new(schema.event_ports(), E::CLAP_NOTE_PORTS).map_err(PluginError::from)?;
    if notes.has_input_dialect(chassis_runtime::events::EventDialect::Notes)
        && E::CLAP_MAX_NOTE_EVENTS == 0
    {
        return Err(PluginError::Message(
            "CLAP note input requires a positive event bound",
        ));
    }
    if E::CLAP_MAX_NOTE_EVENTS > E::CLAP_MAX_INPUT_EVENTS {
        return Err(PluginError::Message(
            "CLAP note event bound exceeds total input event bound",
        ));
    }
    if (notes.has_input_dialect(chassis_runtime::events::EventDialect::Midi1)
        || notes.has_input_dialect(chassis_runtime::events::EventDialect::Ump))
        && E::CLAP_MAX_MIDI_EVENTS == 0
    {
        return Err(PluginError::Message(
            "CLAP MIDI input requires a positive event bound",
        ));
    }
    if notes.has_input_dialect(chassis_runtime::events::EventDialect::Midi1)
        && E::CLAP_MAX_INPUT_SYSEX_BYTES == 0
    {
        return Err(PluginError::Message(
            "CLAP MIDI 1 input requires a positive SysEx byte bound",
        ));
    }
    if E::CLAP_MAX_MIDI_EVENTS > E::CLAP_MAX_INPUT_EVENTS {
        return Err(PluginError::Message(
            "CLAP MIDI event bound exceeds total input event bound",
        ));
    }
    if !schema.parameters().is_empty() && E::CLAP_MAX_PARAMETER_EVENTS == 0 {
        return Err(PluginError::Message(
            "CLAP parameter projection requires a positive event bound",
        ));
    }
    if E::CLAP_MAX_PARAMETER_EVENTS > E::CLAP_MAX_INPUT_EVENTS {
        return Err(PluginError::Message(
            "CLAP parameter event bound exceeds total input event bound",
        ));
    }
    let parameters = ClapStateProjection::new(component, E::CLAP_PARAMETER_IDS)
        .map_err(PluginError::from)?
        .with_input_event_bound(E::CLAP_MAX_INPUT_EVENTS);
    let outbox = if D::MAX_PENDING_NOTIFICATIONS == 0 {
        None
    } else {
        Some(Arc::new(ControlOutbox::new(
            D::MAX_PENDING_NOTIFICATIONS,
            D::MAX_DELIVERIES_PER_CALLBACK,
        )?))
    };
    Ok(ChassisShared {
        parameters: Arc::new(parameters),
        notes: Arc::new(notes),
        render: Arc::new(RenderState::default()),
        tail: AtomicU32::new(0),
        tail_notification_pending: AtomicBool::new(false),
        failure_restart_sent: AtomicBool::new(false),
        outbox,
    })
}

fn new_main_thread<'a, E, D>(
    component: BoundComponent<E::Component>,
    shared: &ChassisShared,
    supports_f64: bool,
    host: HostMainThreadHandle<'a>,
) -> Result<ChassisMainThread<'a, E, D>, PluginError>
where
    E: ClapExport,
    D: ClapController<E::Component>,
{
    let schema = component.schema();
    let mut audio = ClapAudioConfiguration::new(schema.audio_ports(), E::CLAP_AUDIO_PORTS)
        .map_err(PluginError::from)?;
    if !schema.audio_io_policy().accepts(audio.audio_io()) {
        return Err(PluginError::Message(
            "CLAP audio mapping is unsupported by the component audio I/O policy",
        ));
    }
    if supports_f64 {
        audio = audio.with_f64_support();
    }
    let controller = shared
        .outbox
        .as_ref()
        .map(|_| {
            ControllerState::<D>::new::<E::Component>(
                component.definition(),
                schema.parameters().len(),
            )
            .map(RefCell::new)
        })
        .transpose()?;
    let host_params = shared
        .outbox
        .as_ref()
        .and_then(|_| host.get_extension::<HostParams>());
    let main_thread = ChassisMainThread {
        component,
        audio,
        notes: Arc::clone(&shared.notes),
        shared: Arc::clone(&shared.parameters),
        render: Arc::clone(&shared.render),
        latency: AtomicU32::new(0),
        host,
        host_params,
        outbox: shared.outbox.as_ref().map(Arc::clone),
        controller,
        controller_deferred: Cell::new(false),
    };
    if main_thread.controller.is_some() {
        main_thread.host.as_shared().request_callback();
    }
    Ok(main_thread)
}

impl<'host, E, D> PluginMainThread<'host, ChassisShared> for ChassisMainThread<'host, E, D>
where
    E: ClapExport,
    D: ClapController<E::Component>,
{
    fn on_main_thread(&self) {
        let Some(outbox) = &self.outbox else {
            return;
        };
        outbox.begin_service();
        let controller = self
            .controller
            .as_ref()
            .expect("enabled outbox owns a controller");
        let Ok(mut controller) = controller.try_borrow_mut() else {
            self.controller_deferred.set(true);
            return;
        };
        let (requested, panic) =
            controller.run::<E::Component>(&self.shared, outbox, self.host_params.is_some());
        drop(controller);
        // Host callbacks may reenter. Publish and release every controller borrow first.
        if outbox.has_pending()
            && let Some(params) = self.host_params
        {
            params.request_flush(self.host.as_shared());
        }
        let deferred = self.controller_deferred.replace(false);
        if requested || deferred {
            outbox.request_callback(*self.host.as_shared());
        }
        if self.shared.check_healthy().is_err() {
            self.host.as_shared().request_restart();
        }
        if let Some(payload) = panic {
            std::panic::resume_unwind(payload);
        }
    }
}

fn activate_processor<'a, E, P, M, D>(
    host: HostAudioProcessorHandle<'a>,
    main_thread: &ChassisMainThread<'_, E, D>,
    shared: &'a ChassisShared,
    audio_config: PluginAudioConfiguration,
) -> Result<ChassisAudioProcessor<'a, P, M>, PluginError>
where
    E: ClapExport,
    E::Component: Component<Processor = P>,
    D: ClapController<E::Component>,
    P: Processor,
{
    let process = map_process_config(audio_config, E::CLAP_MAX_PARAMETER_EVENTS)?
        .with_max_note_events(E::CLAP_MAX_NOTE_EVENTS)
        .with_max_output_note_events(E::CLAP_MAX_OUTPUT_NOTE_EVENTS)
        .with_midi_input_limits(MidiEventLimits::new(
            E::CLAP_MAX_MIDI_EVENTS,
            E::CLAP_MAX_INPUT_SYSEX_BYTES,
        ))
        .with_midi_output_limits(MidiEventLimits::new(
            E::CLAP_MAX_OUTPUT_MIDI_EVENTS,
            E::CLAP_MAX_OUTPUT_SYSEX_BYTES,
        ));
    let (runtime, activation_custom_generation) =
        projected_runtime(&main_thread.component, shared)?;

    let input = InputScratch::new(
        E::CLAP_MAX_PARAMETER_EVENTS,
        E::CLAP_MAX_NOTE_EVENTS,
        E::CLAP_MAX_INPUT_EVENTS,
        process.midi_input_limits(),
    )?;
    let mut control_values = Vec::new();
    control_values
        .try_reserve_exact(shared.parameters.len())
        .map_err(PluginError::from)?;
    control_values.resize(shared.parameters.len(), ControlSnapshot::plain(0.0));
    let changed_parameters = vec![false; shared.parameters.len()];
    let mut process_slots = Vec::new();
    process_slots
        .try_reserve_exact(main_thread.audio.process_slots().len())
        .map_err(PluginError::from)?;
    process_slots.extend_from_slice(main_thread.audio.process_slots());

    let audio_scratch = raw_audio::AudioScratch::new(&process_slots)?;
    let mut processor = ChassisAudioProcessor {
        runtime,
        host_tail: host.get_extension::<HostTail>(),
        host,
        restart_sent: false,
        shared,
        input,
        control_values,
        changed_parameters,
        parameter_generation: None,
        activation_custom_generation,
        custom_state_pending: false,
        process_slots,
        audio_scratch,
        _precision: PhantomData::<fn() -> M>,
    };
    processor
        .runtime
        .activate(
            &main_thread.component,
            process,
            main_thread.audio.audio_io(),
        )
        .map_err(|_| PluginError::Message("Chassis component activation failed"))?;

    // Publish before any reentrant host notification; activation itself is on
    // the main thread, so defer tail.changed until an audio callback.
    shared.publish_tail_snapshot(processor.runtime.active_tail().expect("runtime is active"));
    let latency = processor
        .runtime
        .active_latency()
        .ok_or(PluginError::Message(
            "Chassis runtime did not publish activation latency",
        ))?
        .get();
    let previous_latency = main_thread.latency.swap(latency, Ordering::AcqRel);
    if previous_latency != latency
        && let Some(host_latency) = main_thread.host.get_extension::<HostLatency>()
    {
        host_latency.changed(&main_thread.host);
    }

    Ok(processor)
}

impl<E, D> PluginAudioPortsImpl for ChassisMainThread<'_, E, D>
where
    E: ClapExport,
    D: ClapController<E::Component>,
{
    fn count(&self, is_input: bool) -> u32 {
        self.audio.count(if is_input {
            AudioPortDirection::Input
        } else {
            AudioPortDirection::Output
        })
    }

    fn get(&self, index: u32, is_input: bool, writer: &mut AudioPortInfoWriter) {
        let direction = if is_input {
            AudioPortDirection::Input
        } else {
            AudioPortDirection::Output
        };
        if let Some(info) = self.audio.info(index, direction) {
            writer.set(&info);
        }
    }
}

impl<E, D> PluginNotePortsImpl for ChassisMainThread<'_, E, D>
where
    E: ClapExport,
    D: ClapController<E::Component>,
{
    fn count(&self, is_input: bool) -> u32 {
        self.notes.count(is_input)
    }

    fn get(&self, index: u32, is_input: bool, writer: &mut NotePortInfoWriter) {
        if let Some(info) = self.notes.info(index, is_input) {
            writer.set(&info);
        }
    }
}

impl<E, D> PluginLatencyImpl for ChassisMainThread<'_, E, D>
where
    E: ClapExport,
    D: ClapController<E::Component>,
{
    fn get(&self) -> u32 {
        self.latency.load(Ordering::Acquire)
    }
}

impl<E, D> PluginMainThreadParams for ChassisMainThread<'_, E, D>
where
    E: ClapExport,
    D: ClapController<E::Component>,
{
    fn count(&self) -> u32 {
        u32::try_from(self.shared.len()).expect("validated parameter count fits u32")
    }

    fn get_info(&self, param_index: u32, writer: &mut clack_extensions::params::ParamInfoWriter) {
        let Some(binding) = usize::try_from(param_index)
            .ok()
            .filter(|&index| index < self.shared.len())
            .map(|index| self.shared.binding(index))
        else {
            return;
        };
        let module = binding
            .descriptor()
            .key()
            .as_str()
            .rsplit_once('/')
            .map_or(&[][..], |(module, _)| module.as_bytes());
        let (minimum, maximum) = binding.plain_range();
        writer.set(&ParamInfo {
            id: binding.id(),
            flags: binding.flags(),
            cookie: Cookie::empty(),
            name: binding.descriptor().name().as_bytes(),
            module,
            min_value: minimum,
            max_value: maximum,
            default_value: binding
                .store_plain(self.component.defaults().parameters())
                .expect("CLAP admission checked the bound defaults"),
        });
    }

    fn get_value(&self, param_id: ClapId) -> Option<f64> {
        let index = self.shared.index_for_id(param_id)?;
        let value = self.shared.value_control(index).ok()?;
        self.shared.check_healthy().ok()?;
        Some(value)
    }

    fn value_to_text(
        &self,
        param_id: ClapId,
        value: f64,
        writer: &mut ParamDisplayWriter,
    ) -> core::fmt::Result {
        self.shared
            .binding_for_id(param_id)
            .ok_or(core::fmt::Error)?
            .format_control(value, writer)
    }

    fn text_to_value(&self, param_id: ClapId, text: &std::ffi::CStr) -> Option<f64> {
        self.shared
            .binding_for_id(param_id)?
            .parse_control(text.to_str().ok()?)
    }

    fn flush(&self, input: &InputEvents, output: &mut OutputEvents) {
        let result = self.shared.apply_input(input);
        if let Some(outbox) = &self.outbox {
            outbox.drain(&self.shared, output);
            if outbox.has_pending() {
                outbox.request_callback(*self.host.as_shared());
            }
        }
        if result.is_err() {
            if let Some(outbox) = &self.outbox {
                outbox.request_callback(*self.host.as_shared());
            }
            self.host.as_shared().request_restart();
        }
    }
}

impl<E, D> PluginRenderImpl for ChassisMainThread<'_, E, D>
where
    E: ClapExport,
    D: ClapController<E::Component>,
{
    fn has_hard_realtime_requirement(&self) -> bool {
        false
    }

    fn set(&self, mode: RenderMode) -> Result<(), PluginError> {
        self.render.set(mode);
        Ok(())
    }
}

impl<E, D> PluginStateImpl for ChassisMainThread<'_, E, D>
where
    E: ClapExport,
    D: ClapController<E::Component>,
{
    fn save(&self, output: &mut OutputStream) -> Result<(), PluginError> {
        let encoded = self
            .shared
            .encode_state(StateLimits::default())
            .map_err(|error| state_error(&error))?;
        write_bounded_state(output, &encoded)
    }

    fn load(&self, input: &mut InputStream) -> Result<(), PluginError> {
        // Borrow first: a reentrant controller/load must never wait on its own
        // suspended operation. Ordinary concurrent audio delivery is not failure.
        let mut controller = self
            .controller
            .as_ref()
            .map(|controller| {
                controller
                    .try_borrow_mut()
                    .map_err(|_| PluginError::Message("CLAP controller is busy"))
            })
            .transpose()?;
        if self
            .outbox
            .as_ref()
            .is_some_and(|outbox| outbox.reentered_offer())
        {
            return Err(PluginError::Message(
                "CLAP state load reentered host output",
            ));
        }
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let limits = StateLimits::default();
            let encoded = read_bounded_state(input, limits.max_total_bytes)?;
            let candidate = self
                .component
                .decode_state(&encoded, limits)
                .map_err(PluginError::from)?;
            let prepared = self
                .shared
                .prepare_state(&candidate)
                .map_err(|error| state_error(&error))?;
            // Stream, component and projection preparation are finished. Block
            // host offers only across the canonical state/gesture commit.
            let claim = self
                .outbox
                .as_ref()
                .map(|outbox| {
                    outbox.claim_mutation().ok_or(PluginError::Message(
                        "CLAP state load delivery claim is busy",
                    ))
                })
                .transpose()?;
            let retired = self
                .shared
                .publish_state(prepared)
                .map_err(|error| state_error(&error))?;
            if let Some(controller) = &mut controller {
                controller.protocol.invalidate_changes();
            }
            drop(claim);
            drop(retired);
            Ok::<(), PluginError>(())
        }));
        let faulted = self.shared.check_healthy().is_err();
        if faulted && let (Some(controller), Some(outbox)) = (&mut controller, &self.outbox) {
            controller.fail(outbox);
        }
        drop(controller);
        // A stream/policy callback may have reentered main service while the
        // controller was borrowed. Preserve that request on rejection and panic too.
        let deferred = self.controller_deferred.replace(false);
        if let Some(outbox) = &self.outbox
            && (deferred || faulted)
        {
            outbox.request_callback(*self.host.as_shared());
        }
        if faulted {
            self.host.as_shared().request_restart();
        }
        match result {
            Ok(result) => result?,
            Err(payload) => std::panic::resume_unwind(payload),
        }
        // A loaded state replaces host-visible plain values; CLAP requires the
        // plugin to request a value rescan rather than assuming hosts poll.
        if self.shared.len() != 0
            && let Some(params) = self.host.get_extension::<HostParams>()
        {
            params.rescan(&self.host, ParamRescanFlags::VALUES);
        }
        // State can replace activation-time resources before another process call.
        // Request preparation now; the host may still defer the restart.
        self.host.as_shared().request_restart();
        Ok(())
    }
}

impl<'a, E, P, D> PluginAudioProcessor<'a, ChassisShared, ChassisMainThread<'a, E, D>>
    for ChassisAudioProcessor<'a, P, F32Only>
where
    E: ClapExport,
    E::Component: Component<Processor = P>,
    D: ClapController<E::Component>,
    P: ChassisProcess<f32> + Processor + Send + 'static,
{
    fn activate(
        host: HostAudioProcessorHandle<'a>,
        main_thread: &ChassisMainThread<'_, E, D>,
        shared: &'a ChassisShared,
        audio_config: PluginAudioConfiguration,
    ) -> Result<Self, PluginError> {
        activate_processor::<E, P, F32Only, D>(host, main_thread, shared, audio_config)
    }

    fn process(
        &mut self,
        process: ClapProcess,
        audio: Audio,
        mut events: Events,
    ) -> Result<ProcessStatus, PluginError> {
        self.process_block::<f32>(process, audio, &mut events)
    }

    fn deactivate(mut self, _main_thread: &ChassisMainThread<'_, E, D>) {
        let _ = self.runtime.deactivate();
    }

    fn reset(&mut self) {
        self.reset_runtime();
    }

    fn start_processing(&mut self) -> Result<(), PluginError> {
        self.start_runtime_processing()
    }

    fn stop_processing(&mut self) {
        self.report_failed_run();
    }
}

impl<'a, E, P, D> PluginAudioProcessor<'a, ChassisShared, ChassisMainThread<'a, E, D>>
    for ChassisAudioProcessor<'a, P, F32AndF64>
where
    E: ClapExport,
    E::Component: Component<Processor = P>,
    D: ClapController<E::Component>,
    P: ChassisProcess<f32> + ChassisProcess<f64> + Processor + Send + 'static,
{
    fn activate(
        host: HostAudioProcessorHandle<'a>,
        main_thread: &ChassisMainThread<'_, E, D>,
        shared: &'a ChassisShared,
        audio_config: PluginAudioConfiguration,
    ) -> Result<Self, PluginError> {
        activate_processor::<E, P, F32AndF64, D>(host, main_thread, shared, audio_config)
    }

    fn process(
        &mut self,
        process: ClapProcess,
        mut audio: Audio,
        mut events: Events,
    ) -> Result<ProcessStatus, PluginError> {
        let precision = sample_precision(&mut audio, &self.process_slots)?;
        match precision {
            ClapSamplePrecision::F32 => self.process_block::<f32>(process, audio, &mut events),
            ClapSamplePrecision::F64 => self.process_block::<f64>(process, audio, &mut events),
        }
    }

    fn deactivate(mut self, _main_thread: &ChassisMainThread<'_, E, D>) {
        let _ = self.runtime.deactivate();
    }

    fn reset(&mut self) {
        self.reset_runtime();
    }

    fn start_processing(&mut self) -> Result<(), PluginError> {
        self.start_runtime_processing()
    }

    fn stop_processing(&mut self) {
        self.report_failed_run();
    }
}

impl<P, M> PluginAudioProcessorParams for ChassisAudioProcessor<'_, P, M>
where
    P: Processor + Send + 'static,
{
    fn flush(&mut self, input: &InputEvents, output: &mut OutputEvents) {
        self.flush_parameters(input, output);
    }
}

impl<P, M> ChassisAudioProcessor<'_, P, M>
where
    P: Processor,
{
    fn flush_parameters(&self, input: &InputEvents, output: &mut OutputEvents) {
        let result = self.shared.parameters.apply_input(input);
        if let Some(outbox) = &self.shared.outbox {
            outbox.drain(&self.shared.parameters, output);
            if outbox.has_pending() {
                outbox.request_callback(*self.host.as_shared());
            }
        }
        if result.is_err() {
            // Flush cannot return an error. A terminal publication fault also
            // rejects processing and reactivation; let the host end this run.
            if let Some(outbox) = &self.shared.outbox {
                outbox.request_callback(*self.host.as_shared());
            }
            self.host.as_shared().request_restart();
        }
    }

    fn reset_runtime(&mut self) {
        // The runtime records a failed run before a reset panic reaches Clack.
        // CLAP reset cannot report failure, and a failed run has no new tail.
        if self.shared.parameters.check_healthy().is_ok() {
            if self.runtime.reset().is_ok() {
                self.publish_tail();
            } else {
                self.report_failed_run();
            }
        }
    }

    // A returned DSP error reaches here immediately. Clack catches panics
    // outside this adapter, so observe those on a later callback, never in Drop.
    fn report_failed_run(&mut self) {
        if self.restart_sent || self.runtime.check_processing().is_ok() {
            return;
        }
        self.restart_sent = true;
        // Only the request budget is shared, not processor state or payload.
        if !self
            .shared
            .failure_restart_sent
            .swap(true, Ordering::Relaxed)
        {
            self.host.as_shared().request_restart();
        }
    }

    fn ensure_processing_usable(&self) -> Result<(), PluginError> {
        self.shared.parameters.check_healthy().map_err(sync_error)?;
        self.runtime.check_processing().map_err(|_| {
            PluginError::Message("Chassis activation is unusable; deactivate before reuse")
        })
    }

    fn publish_tail(&mut self) {
        self.shared
            .publish_tail_snapshot(self.runtime.active_tail().expect("runtime is active"));
        self.notify_tail();
    }

    fn notify_tail(&mut self) {
        if self
            .shared
            .tail_notification_pending
            .swap(false, Ordering::Relaxed)
            && let Some(extension) = self.host_tail
        {
            extension.changed(&mut self.host);
        }
    }

    fn process_block<S>(
        &mut self,
        process: ClapProcess,
        audio: Audio,
        events: &mut Events,
    ) -> Result<ProcessStatus, PluginError>
    where
        P: ChassisProcess<S>,
        S: ClapSample,
    {
        let result = self.process_block_inner::<S>(process, audio, events);
        if result.is_err() {
            self.report_failed_run();
            self.shared
                .report_audio_publication_fault(*self.host.as_shared());
        }
        result
    }

    fn start_runtime_processing(&mut self) -> Result<(), PluginError> {
        if let Err(error) = self.ensure_processing_usable() {
            self.report_failed_run();
            self.shared
                .report_audio_publication_fault(*self.host.as_shared());
            return Err(error);
        }
        self.notify_tail();
        Ok(())
    }

    fn process_block_inner<S>(
        &mut self,
        process: ClapProcess,
        audio: Audio,
        events: &mut Events,
    ) -> Result<ProcessStatus, PluginError>
    where
        P: ChassisProcess<S>,
        S: ClapSample,
    {
        self.ensure_processing_usable()?;
        self.sync_parameters()?;
        let generation = self.parameter_generation;
        if generation.is_some() {
            self.shared
                .parameters
                .modulation
                .sync_into(&mut self.runtime)
                .map_err(|_| PluginError::Message("Invalid CLAP modulation projection"))?;
        }
        let transport = transport::map(process.transport)?;
        let mut buffers =
            ClapBufferSource::<S>::new(audio, &self.process_slots, &mut self.audio_scratch)?;
        let frame_count = buffers.frame_count();

        self.input
            .normalize(
                &self.shared.parameters,
                &self.shared.notes,
                events.input,
                frame_count,
            )
            .map_err(PluginError::Message)?;
        let parameter_events = ParameterEvents::new(
            &self.input.parameters,
            frame_count,
            self.input.maximum_parameters,
        )
        .map_err(|_| PluginError::Message("Invalid CLAP parameter event stream"))?;
        let note_events = NoteEvents::new(&self.input.notes, frame_count, self.input.maximum_notes)
            .map_err(|_| PluginError::Message("Invalid CLAP note event stream"))?;
        let midi_source = ClapMidiInput {
            input: events.input,
            records: &self.input.midi,
        };
        let midi_events = MidiEvents::new(
            &midi_source,
            frame_count,
            self.input.midi_limits.max_events(),
            self.input.midi_limits.max_sysex_bytes(),
        )
        .map_err(|_| PluginError::Message("Invalid CLAP MIDI event stream"))?;
        let context = ProcessContext::with_events(
            self.shared.render.process_mode(),
            &transport,
            parameter_events,
            note_events,
            midi_events,
        )
        .with_input_order(&self.input.order)
        .map_err(|_| PluginError::Message("Invalid CLAP mixed input order"))?;
        // Validate the complete source before withholding controls. Notes retain
        // their order and continue while old custom resources remain active.
        let context = if generation.is_some() {
            context
        } else {
            context.without_parameter_events()
        };
        if let Some(outbox) = &self.shared.outbox {
            // Untimed controls precede all timed DSP output, including time zero.
            outbox.drain(&self.shared.parameters, events.output);
            if outbox.has_pending() {
                outbox.request_callback(*self.host.as_shared());
            }
        }
        let mut output = ClapEventOutput {
            configuration: &self.shared.notes,
            output: events.output,
        };
        self.runtime
            .process_source_with_output(frame_count, context, &mut buffers, &mut output)
            .map_err(|_| PluginError::Message("Invalid Chassis process block"))?;

        self.publish_parameter_completion(generation)?;
        // This private replica represents consumed DSP until the next block start.
        // Do not remap a newer normalized control after product DSP/tail completion.
        self.publish_tail();

        if !self.restart_sent && self.runtime.restart_requested() {
            self.restart_sent = true;
            self.host.as_shared().request_restart();
        }

        Ok(ProcessStatus::Continue)
    }

    fn publish_parameter_completion(
        &mut self,
        generation: Option<ParameterGeneration>,
    ) -> Result<(), PluginError> {
        // External held input survives a newer state publication, including
        // while old resources are gated. It is not part of the base-state CAS.
        self.shared
            .parameters
            .modulation
            .retain_endpoints(&self.input.parameters);
        let base_changed = self.input.parameters.iter().any(|event| {
            !matches!(
                event.change(),
                chassis_runtime::automation::ParameterEventChange::Modulate { .. }
            )
        });
        if generation.is_some() && base_changed {
            self.changed_parameters.fill(false);
            for event in &self.input.parameters {
                if !matches!(
                    event.change(),
                    chassis_runtime::automation::ParameterEventChange::Modulate { .. }
                ) {
                    self.changed_parameters[usize::try_from(event.parameter().get())
                        .expect("admitted parameter fits usize")] = true;
                }
            }
            // Runtime completion changed the whole-store cache invariant. A
            // failed/aborted publication must not let next-block synchronization skip restoration.
            self.parameter_generation = None;
            self.parameter_generation = self
                .shared
                .parameters
                .publish_parameters(
                    self.runtime.parameters(),
                    generation,
                    &mut self.control_values,
                    &self.changed_parameters,
                )
                .map_err(sync_error)?;
        }
        Ok(())
    }

    fn sync_parameters(&mut self) -> Result<(), PluginError> {
        if self.custom_state_pending {
            return Ok(());
        }
        match self.shared.parameters.sync_into(
            self.runtime.parameters_mut(),
            &mut self.control_values,
            self.parameter_generation,
            self.activation_custom_generation,
        ) {
            Ok(generation) => self.parameter_generation = generation,
            Err(ParameterSyncError::CustomStateChanged) => {
                // Sticky even after reset, repeated loads, or a custom reversion.
                // A block already in flight may finish its old-generation DSP;
                // its CAS cannot overwrite the accepted replacement state.
                self.custom_state_pending = true;
                self.parameter_generation = None;
            }
            Err(error) => return Err(sync_error(error)),
        }
        Ok(())
    }
}

fn sync_error(error: ParameterSyncError) -> PluginError {
    PluginError::Message(match error {
        ParameterSyncError::Publication(parameters::PublicationError::GenerationExhausted) => {
            "Chassis parameter revision exhausted; replace this instance"
        }
        ParameterSyncError::Publication(parameters::PublicationError::Interrupted) => {
            "Chassis parameter publication interrupted; replace this instance"
        }
        _ => "CLAP parameter projection could not reach the audio processor",
    })
}

fn state_error(_error: &StateProjectionError) -> PluginError {
    PluginError::Message("Invalid Chassis complete state")
}

fn read_bounded_state(input: &mut InputStream, maximum: usize) -> Result<Vec<u8>, PluginError> {
    let mut encoded = Vec::new();
    let mut chunk = [0_u8; 4096];
    loop {
        let count = input.read(&mut chunk).map_err(PluginError::from)?;
        if count == 0 {
            break;
        }
        if count > chunk.len() {
            return Err(PluginError::Message(
                "CLAP state stream returned an invalid read count",
            ));
        }
        let Some(new_length) = encoded.len().checked_add(count) else {
            return Err(PluginError::Message("CLAP state stream size overflow"));
        };
        if new_length > maximum {
            return Err(PluginError::Message(
                "CLAP state stream exceeds Chassis bounds",
            ));
        }
        encoded.extend_from_slice(&chunk[..count]);
    }
    Ok(encoded)
}

fn write_bounded_state(output: &mut OutputStream, encoded: &[u8]) -> Result<(), PluginError> {
    let mut offset = 0;
    while offset < encoded.len() {
        let count = output
            .write(&encoded[offset..])
            .map_err(PluginError::from)?;
        if count == 0 {
            return Err(PluginError::Message("CLAP state stream made no progress"));
        }
        if count > encoded.len() - offset {
            return Err(PluginError::Message(
                "CLAP state stream returned an invalid write count",
            ));
        }
        offset += count;
    }
    Ok(())
}

fn map_process_config(
    config: PluginAudioConfiguration,
    max_parameter_events: u32,
) -> Result<ProcessConfig, PluginError> {
    const CLAP_MAX_FRAMES: u32 = 2_147_483_647;

    let minimum = NonZeroU32::new(config.min_frames_count).ok_or(PluginError::Message(
        "CLAP minimum frame count must be positive",
    ))?;
    let maximum = NonZeroU32::new(config.max_frames_count).ok_or(PluginError::Message(
        "CLAP maximum frame count must be positive",
    ))?;

    if config.min_frames_count > CLAP_MAX_FRAMES || config.max_frames_count > CLAP_MAX_FRAMES {
        return Err(PluginError::Message(
            "CLAP frame bounds exceed the specification limit",
        ));
    }

    ProcessConfig::new(
        config.sample_rate,
        Some(minimum),
        maximum,
        max_parameter_events,
    )
    .map_err(|_| PluginError::Message("Invalid CLAP process configuration"))
}

#[cfg(test)]
mod tests {
    use super::*;
    // A MIDI 2-only deployment needs a count bound, not a fictitious SysEx
    // capacity. Exercise instance setup, not just note-port metadata.
    #[derive(Default)]
    struct UmpOnly<const COUNT: u32>;
    impl<const COUNT: u32> Component for UmpOnly<COUNT> {
        type Processor = Self;
        type ActivationError = core::convert::Infallible;
        fn schema(
            &self,
        ) -> Result<
            chassis_runtime::schema::ComponentSchema,
            chassis_runtime::schema::ComponentSchemaError,
        > {
            use chassis_runtime::schema::ComponentSchema;
            use chassis_runtime::{
                audio::{AudioIoConfigurationSpec, AudioIoPolicy},
                events::{EventDialect, EventPortDescriptor, EventPortDirection, EventPortKey},
                schema::{ComponentId, StateSchemaVersion},
            };
            ComponentSchema::new(
                ComponentId::new("test.ump-only").unwrap(),
                StateSchemaVersion::new(1),
                vec![],
                AudioIoPolicy::enumerated(vec![AudioIoConfigurationSpec::new(vec![])]),
                vec![EventPortDescriptor::new(
                    EventPortKey::new("ump"),
                    "UMP",
                    EventPortDirection::Input,
                    &[EventDialect::Ump],
                )],
                vec![],
            )
        }
        fn activate(
            &self,
            _: &chassis_runtime::process::ActivationConfig<'_>,
            _: &chassis_runtime::parameters::ParameterStore,
            _: &[chassis_runtime::state::StateEntry],
        ) -> Result<Self, Self::ActivationError> {
            Ok(Self)
        }
    }
    impl<const COUNT: u32> Processor for UmpOnly<COUNT> {}
    impl<const COUNT: u32> ClapExport for UmpOnly<COUNT> {
        type Component = Self;

        fn create_component() -> Self {
            Self
        }

        const CLAP_DESCRIPTOR: ClapDescriptor = ClapDescriptor {
            features: &[c"note-effect"],
            version: env!("CARGO_PKG_VERSION"),
            ..ClapDescriptor::new("test.ump-only", "UMP only")
        };
        const CLAP_AUDIO_PORTS: &'static [ClapAudioPort] = &[];
        const CLAP_NOTE_PORTS: &'static [ClapNotePort] = &[ClapNotePort::new(
            chassis_runtime::events::EventPortKey::new("ump"),
            1,
            chassis_runtime::events::EventDialect::Ump,
        )];
        const CLAP_MAX_MIDI_EVENTS: u32 = COUNT;
    }

    #[test]
    fn midi2_only_setup_requires_event_capacity_but_no_sysex_capacity() {
        assert!(
            new_shared::<UmpOnly<0>, NoController>(&BoundComponent::new(UmpOnly::<0>).unwrap())
                .is_err()
        );
        let shared =
            new_shared::<UmpOnly<1>, NoController>(&BoundComponent::new(UmpOnly::<1>).unwrap())
                .unwrap();
        let events = [clack_plugin::events::event_types::Midi2Event::new(
            0,
            0,
            [u32::MAX; 4],
        )];
        let input = InputEvents::from_buffer(&events);
        let mut scratch = InputScratch::new(0, 0, 1, MidiEventLimits::new(1, 0)).unwrap();
        scratch
            .normalize(&shared.parameters, &shared.notes, &input, 8)
            .unwrap();
        let source = ClapMidiInput {
            input: &input,
            records: &scratch.midi,
        };
        let admitted = MidiEvents::new(&source, 8, 1, 0).unwrap();
        assert_eq!(admitted.sysex_bytes(), 0);
        assert_eq!(
            admitted.iter().next().unwrap().message(),
            chassis_runtime::midi::MidiMessage::Ump([u32::MAX; 4])
        );
        assert!(
            new_shared::<UmpOnly<1025>, NoController>(
                &BoundComponent::new(UmpOnly::<1025>).unwrap()
            )
            .is_err()
        );
    }

    #[test]
    fn maps_clap_process_bounds_and_parameter_event_budget() {
        let config = PluginAudioConfiguration {
            sample_rate: 48_000.0,
            min_frames_count: 1,
            max_frames_count: 128,
        };
        let mapped = map_process_config(config, 7).expect("CLAP configuration is valid");
        assert!((mapped.sample_rate() - 48_000.0).abs() <= f64::EPSILON);
        assert_eq!(mapped.guaranteed_min_frames().map(NonZeroU32::get), Some(1));
        assert_eq!(mapped.max_frames().get(), 128);
        assert_eq!(mapped.max_parameter_events(), 7);

        assert!(
            map_process_config(
                PluginAudioConfiguration {
                    sample_rate: 48_000.0,
                    min_frames_count: 0,
                    max_frames_count: 128,
                },
                7,
            )
            .is_err()
        );
    }

    #[test]
    fn render_state_maps_clap_mode_to_process_mode() {
        let render = RenderState::default();
        assert_eq!(render.process_mode(), ProcessMode::Realtime);
        render.set(RenderMode::Offline);
        assert_eq!(render.process_mode(), ProcessMode::Offline);
        render.set(RenderMode::Realtime);
        assert_eq!(render.process_mode(), ProcessMode::Realtime);
    }
}
