//! Explicit component/processor lifecycle contracts.
//!
//! The framework-owned [`InstanceRuntime`] is the durable authority for one
//! component instance's immutable schema, base parameter state, semantic state,
//! and active lifecycle.

use core::{fmt, mem, num::NonZeroU64};
use std::{sync::Arc, vec::Vec};

use crate::{
    audio::{
        AudioEndpointError, AudioIoConfiguration, AudioIoConfigurationError, AudioPortDescriptor,
        AudioPortIndex, AudioPortKey, ConfiguredAudioPort, ResolvedAudioIoConfiguration,
    },
    automation::{ParameterEventChange, ParameterEvents},
    buffer::{BufferAccessError, ChannelBuffer, InputEndpoint, OutputEndpoint},
    controls::{self, ControlError, ControlObservation, GestureProtocol, ParameterControls},
    events::{
        EventOutputError, EventPortDescriptor, EventPortIndex, EventPortKey, EventSink,
        NoteEventPortError,
    },
    midi::MidiEventPortError,
    parameters::{ParameterEventValueError, ParameterIndex, ParameterStore, ParameterValuesMut},
    process::{
        ActivationConfig, ChannelBufferSlice, ProcessBlock, ProcessBlockError, ProcessBufferSource,
        ProcessConfig, ProcessContext,
    },
    schema::{ComponentSchema, ComponentSchemaError},
    state::{StateEntry, StateMigration},
};

mod audio_buffers;
mod preparation;
mod semantic_state;

pub use preparation::{
    PreparedState, PreparedStateProcessor, StatePreparation, StatePreparationError,
};
pub use semantic_state::{
    ComponentStateError, StateExportError, StateLoadError, StateValidationError,
    ValidatedCustomState, ValidatedState,
};

use audio_buffers::AudioBufferValidation;

/// Immutable product definition/factory for one Chassis component type.
///
/// The component is not the live mutable processor. [`Self::schema`] supplies
/// its coherent immutable definition; activation creates processor-owned DSP
/// history and resources for one accepted configuration.
pub trait Component {
    /// Realtime processor created for one successful activation.
    type Processor: Processor;

    /// Product-specific activation failure.
    type ActivationError;

    /// Build one coherent immutable component schema for this generation.
    ///
    /// Schema construction is a setup/control-domain operation. [`BoundComponent`]
    /// captures this snapshot once; activation receives that exact frozen generation
    /// through [`ActivationConfig::schema`].
    ///
    /// # Errors
    ///
    /// Returns [`ComponentSchemaError`] when any immutable schema is invalid.
    fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError>;

    /// Default custom entries, combined with descriptor-owned parameter defaults.
    ///
    /// This is a non-realtime construction operation. Entries must be unique,
    /// valid, and outside the reserved `parameter/` namespace.
    fn default_custom_state(&self) -> Vec<StateEntry> {
        Vec::new()
    }

    /// Validate custom state off the realtime thread.
    ///
    /// Check required/unknown fields and relationships among custom fields.
    /// The policy must depend only on this candidate and the immutable component
    /// definition. Defaults and complete replacement candidates are checked at
    /// admission; activation only consumes state already admitted by this definition.
    /// The default rejects all nonempty custom state.
    ///
    /// Parameters are independently editable: every combination of descriptor-
    /// valid values and admitted custom state must be semantically valid.
    /// Coupled values that cannot satisfy this belong together in custom state,
    /// not in independently writable parameters. Resource availability belongs
    /// to activation, not semantic validation.
    ///
    /// # Errors
    ///
    /// Returns a component policy error without publishing any candidate.
    fn validate_custom_state(&self, custom: &[StateEntry]) -> Result<(), ComponentStateError> {
        if custom.is_empty() {
            Ok(())
        } else {
            Err(ComponentStateError::UnsupportedCustomState)
        }
    }

    /// Adjacent semantic migrations owned by this component, never by a loader.
    fn state_migrations(&self) -> &[&dyn StateMigration<Error = ComponentStateError>] {
        &[]
    }

    /// Prepare one processor from the current complete validated state.
    ///
    /// Allocation and resource preparation belong here, before processing.
    /// Every descriptor-valid parameter combination with admitted custom state
    /// is semantically valid; preparation may fail for operational reasons,
    /// not to impose additional parameter constraints. Processing must handle
    /// admitted effective controls safely until any requested reactivation.
    ///
    /// # Errors
    ///
    /// Returns the product error without publishing a partial activation.
    fn activate(
        &self,
        config: &ActivationConfig<'_>,
        parameters: &ParameterStore,
        custom_state: &[StateEntry],
    ) -> Result<Self::Processor, Self::ActivationError>;
}

/// Processing latency reported by one successfully activated processor.
///
/// Latency is measured in samples at the active sample rate. The runtime
/// snapshots this value during activation so host-visible latency cannot drift
/// while the same activation remains live.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LatencySamples(u32);

impl LatencySamples {
    /// No processing latency.
    pub const ZERO: Self = Self(0);

    /// Construct a latency value from a sample count.
    #[must_use]
    pub const fn new(samples: u32) -> Self {
        Self(samples)
    }

    /// Return the latency in samples.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// Conservative potential output extent after input stops, at the active sample rate.
///
/// This is a separate metadata contract from latency (fixed per activation),
/// current activity, and remaining buffered history. A finite bound covers all
/// post-input output, including output delayed by [`Processor::latency`].
/// Products own decay thresholds and estimation; zero means no post-input tail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TailLength {
    /// Finite upper bound in samples; zero is the canonical no-tail value.
    FiniteSamples(u64),
    /// No finite upper bound is reported.
    Infinite,
}

impl TailLength {
    /// No post-input tail.
    pub const ZERO: Self = Self::FiniteSamples(0);
}

impl Default for TailLength {
    fn default() -> Self {
        Self::ZERO
    }
}

/// Mutable realtime DSP/runtime-history owner while a component is active.
///
/// The format-independent core does not require [`Send`] because a Chassis
/// component may be embedded in a deliberately same-thread runtime. A deployment
/// adapter that transfers processor ownership across threads must add the
/// appropriate `Send` bound at that boundary. `Sync` is not a normal processing
/// requirement because processor mutation remains exclusive.
///
/// `Processor` contains lifecycle and active DSP metadata, not scheduling. Sample
/// precision is expressed by implementing [`Process`], so adding an f64 path
/// later does not require a second processor architecture.
pub trait Processor {
    /// Reset transient DSP history while preserving persistent/control state.
    ///
    /// Stateless processors may use the default no-op implementation.
    fn reset(&mut self) {}

    /// Request a new activation when a valid control change needs different resources.
    ///
    /// Resource compatibility is not semantic validity: every admitted control
    /// combination remains valid state. Keep processing defined and bounded with
    /// the current activation's resources and latency intact until deactivation.
    /// The runtime samples this realtime-safe hook before completing a block
    /// and latches a request until deactivation. Adapters publish completed
    /// parameter endpoints before requesting a host restart. This request
    /// does not guarantee that the host will restart immediately.
    #[must_use]
    fn restart_requested(&self) -> bool {
        false
    }

    /// Return a conservative tail bound for currently consumed controls/resources.
    ///
    /// Chassis samples this after activation and successful process/reset calls.
    /// This query must be realtime-safe and must not allocate, block, or mutate
    /// DSP. Unlike latency, this metadata can change within an activation.
    ///
    /// Report the total conservative post-input output extent, including any
    /// output delayed by [`Self::latency`]. The default [`TailLength::ZERO`]
    /// does not add latency automatically, so processors with nonzero latency
    /// should override this method.
    #[must_use]
    fn tail(&self) -> TailLength {
        TailLength::ZERO
    }

    /// Return the latency established by this activation.
    ///
    /// Products that allocate lookahead, oversampling, convolution, or other
    /// delayed processing resources during activation override this method.
    /// Chassis snapshots the returned value when activation succeeds; changing
    /// processor internals later does not change the active runtime's latency.
    #[must_use]
    fn latency(&self) -> LatencySamples {
        LatencySamples::ZERO
    }
}

/// Processing capability for one sample representation.
pub trait Process<S>: Processor {
    /// Process one already-validated realtime block from any safe buffer source.
    ///
    /// # Errors
    /// Return a typed product failure for essential output or DSP failures.
    /// Failure ends this run; partial audio, output events, and history are not
    /// rolled back.
    fn process(&mut self, block: &mut ProcessBlock<'_, S>) -> Result<(), ProcessError>;
}

/// Realtime-safe product failure with no owned/allocated error payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ProcessError {
    /// A processor requested an incompatible channel operation.
    Buffer(BufferAccessError),
    /// A typed parameter handle or trajectory query was invalid.
    Parameter(crate::automation::ParameterCursorError),
    /// Essential event output could not complete.
    EventOutput(EventOutputError),
    /// Product-specific failure described by static text.
    Message(&'static str),
}

impl From<BufferAccessError> for ProcessError {
    fn from(error: BufferAccessError) -> Self {
        Self::Buffer(error)
    }
}

impl From<crate::automation::ParameterCursorError> for ProcessError {
    fn from(error: crate::automation::ParameterCursorError) -> Self {
        Self::Parameter(error)
    }
}

impl From<crate::parameters::ParameterEventValueError> for ProcessError {
    fn from(error: crate::parameters::ParameterEventValueError) -> Self {
        Self::Parameter(error.into())
    }
}

impl From<EventOutputError> for ProcessError {
    fn from(error: EventOutputError) -> Self {
        Self::EventOutput(error)
    }
}

impl fmt::Display for ProcessError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Buffer(error) => error.fmt(formatter),
            Self::Parameter(error) => error.fmt(formatter),
            Self::EventOutput(error) => error.fmt(formatter),
            Self::Message(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for ProcessError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Buffer(error) => Some(error),
            Self::Parameter(error) => Some(error),
            Self::EventOutput(error) => Some(error),
            Self::Message(_) => None,
        }
    }
}

/// A control-side definition bound to one validated schema generation.
///
/// Construct this once, then use it to create, load, and activate its runtimes.
/// Separate bindings are never interchangeable, even if their schemas compare
/// equal. Keep definition-owned state policy immutable for the binding's lifetime.
/// The active runtime retains the schema, not the definition or a borrow of it.
pub struct BoundComponent<C> {
    definition: C,
    defaults: ValidatedState,
}

impl<C: Component> BoundComponent<C> {
    /// Capture the immutable schema and admit complete defaults once, off audio.
    ///
    /// # Errors
    /// Rejects an invalid schema or invalid defaults without creating a binding.
    pub fn new(definition: C) -> Result<Self, ComponentBindError> {
        let schema = Arc::new(definition.schema().map_err(ComponentBindError::Schema)?);
        let defaults =
            ValidatedState::defaults(&definition, schema).map_err(ComponentBindError::Defaults)?;
        Ok(Self {
            definition,
            defaults,
        })
    }

    /// Borrow the complete defaults admitted at binding.
    pub const fn defaults(&self) -> &ValidatedState {
        &self.defaults
    }

    /// Create an independent inactive runtime from the validated defaults, off audio.
    #[must_use]
    pub fn instantiate(&self) -> InstanceRuntime<C::Processor> {
        self.runtime_with(self.defaults.custom.clone())
    }

    /// Create an inactive runtime with an admitted custom payload and descriptor
    /// base defaults. A deployment can then seed its own coherent control snapshot.
    ///
    /// # Errors
    /// The custom payload must have been admitted by this exact binding.
    pub fn instantiate_with_custom(
        &self,
        custom: ValidatedCustomState,
    ) -> Result<InstanceRuntime<C::Processor>, StateValidationError> {
        if !Arc::ptr_eq(&self.defaults.custom.schema, &custom.schema) {
            return Err(StateValidationError::ComponentBindingMismatch);
        }
        Ok(self.runtime_with(custom))
    }

    fn runtime_with(&self, custom_state: ValidatedCustomState) -> InstanceRuntime<C::Processor> {
        InstanceRuntime {
            parameters: self.defaults.parameters.clone(),
            custom_state,
            modulation: vec![0.0; self.schema().parameters().len()],
            gesture_protocol: None,
            active: None,
        }
    }

    /// Borrow the product's definition, for example to initialize a controller.
    #[must_use]
    pub const fn definition(&self) -> &C {
        &self.definition
    }

    /// Borrow the frozen generation shared by this definition and its runtimes.
    #[must_use]
    pub fn schema(&self) -> &ComponentSchema {
        self.defaults.schema()
    }

    /// Share this generation's immutable metadata without retaining the definition
    /// or copying descriptors. Acquire and release the handle off the audio thread.
    #[must_use]
    pub fn shared_schema(&self) -> Arc<ComponentSchema> {
        Arc::clone(&self.defaults.custom.schema)
    }
}

/// Failure while binding a definition and its complete defaults.
#[derive(Debug)]
pub enum ComponentBindError {
    /// The immutable schema is invalid.
    Schema(ComponentSchemaError),
    /// Complete defaults failed framework or component validation.
    Defaults(StateValidationError),
}

impl fmt::Display for ComponentBindError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Schema(error) => write!(formatter, "invalid component schema: {error}"),
            Self::Defaults(error) => write!(formatter, "invalid component defaults: {error}"),
        }
    }
}

impl std::error::Error for ComponentBindError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Schema(error) => Some(error),
            Self::Defaults(error) => Some(error),
        }
    }
}

/// Framework activation failure before an active processor is published.
#[derive(Debug)]
pub enum ActivateError<E> {
    /// The instance already owns an active processor.
    AlreadyActive,
    /// The supplied definition is not the binding that created the instance.
    ComponentBindingMismatch,
    /// The proposed whole-component I/O configuration failed structural validation.
    InvalidAudioIo(AudioIoConfigurationError),
    /// The structurally valid I/O configuration is not accepted by component policy.
    UnsupportedAudioIo,
    /// The accepted channel topology could not be represented or its validation scratch allocated.
    AudioChannelCapacity,
    /// Product activation failed after the framework configuration was validated.
    Product(E),
}

impl<E> fmt::Display for ActivateError<E>
where
    E: fmt::Display,
{
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AlreadyActive => formatter.write_str("component instance is already active"),
            Self::ComponentBindingMismatch => {
                formatter.write_str("component binding did not create this instance")
            }
            Self::InvalidAudioIo(error) => write!(formatter, "invalid audio I/O: {error}"),
            Self::UnsupportedAudioIo => {
                formatter.write_str("audio I/O configuration is unsupported by component policy")
            }
            Self::AudioChannelCapacity => {
                formatter.write_str("could not prepare audio channel validation capacity")
            }
            Self::Product(error) => write!(formatter, "product activation failed: {error}"),
        }
    }
}

impl<E> std::error::Error for ActivateError<E>
where
    E: std::error::Error + 'static,
{
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::AlreadyActive
            | Self::ComponentBindingMismatch
            | Self::UnsupportedAudioIo
            | Self::AudioChannelCapacity => None,
            Self::InvalidAudioIo(error) => Some(error),
            Self::Product(error) => Some(error),
        }
    }
}

/// Lifecycle operation attempted in the wrong instance phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstanceLifecycleError {
    /// No active processor exists for the requested operation.
    NotActive,
    /// The processor is still owned but must be deactivated before reuse.
    ActivationFailed,
}

impl fmt::Display for InstanceLifecycleError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotActive => formatter.write_str("component instance is not active"),
            Self::ActivationFailed => {
                formatter.write_str("component activation failed; deactivate before reuse")
            }
        }
    }
}

impl std::error::Error for InstanceLifecycleError {}

/// Processing failure through a durable [`InstanceRuntime`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstanceProcessError {
    /// No processor is active.
    NotActive,
    /// A prior failure ended this activation. Deactivate before processing again.
    ActivationFailed,
    /// The supplied prepared state belongs to another or a revoked request.
    StalePreparedState,
    /// A process-time audio endpoint is illegal for this activation.
    InvalidAudioEndpoint(AudioEndpointError),
    /// The process block violated the active configuration or parameter schema.
    InvalidBlock(ProcessBlockError),
    /// Semantic note events targeted invalid event-port capabilities.
    InvalidNoteEvents(NoteEventPortError),
    /// MIDI input targeted invalid event-port capabilities.
    InvalidMidiEvents(MidiEventPortError),
    /// Product DSP failed; no endpoints or completed tail were retained.
    Processor(ProcessError),
}

impl fmt::Display for InstanceProcessError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotActive => formatter.write_str("component instance is not active"),
            Self::ActivationFailed => InstanceLifecycleError::ActivationFailed.fmt(formatter),
            Self::StalePreparedState => formatter.write_str("prepared state is no longer current"),
            Self::InvalidAudioEndpoint(error) => {
                write!(formatter, "invalid audio endpoint: {error}")
            }
            Self::InvalidBlock(error) => write!(formatter, "invalid process block: {error}"),
            Self::InvalidNoteEvents(error) => write!(formatter, "invalid note events: {error}"),
            Self::InvalidMidiEvents(error) => write!(formatter, "invalid MIDI events: {error}"),
            Self::Processor(error) => write!(formatter, "processor failed: {error}"),
        }
    }
}

impl std::error::Error for InstanceProcessError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NotActive | Self::ActivationFailed | Self::StalePreparedState => None,
            Self::InvalidAudioEndpoint(error) => Some(error),
            Self::InvalidBlock(error) => Some(error),
            Self::InvalidNoteEvents(error) => Some(error),
            Self::InvalidMidiEvents(error) => Some(error),
            Self::Processor(error) => Some(error),
        }
    }
}

struct FrozenControls {
    parameters: ParameterStore,
    modulation: Vec<f64>,
}

struct ActiveRuntime<P> {
    process: ProcessConfig,
    audio_ports: Vec<ConfiguredAudioPort>,
    resolved_audio: ResolvedAudioIoConfiguration,
    audio_buffers: AudioBufferValidation,
    latency: LatencySamples,
    tail: TailLength,
    failed: bool,
    restart_requested: bool,
    frozen_controls: Option<FrozenControls>,
    preparation: Option<NonZeroU64>,
    #[cfg(feature = "shared-preparation")]
    shared_preparation: Option<std::sync::Arc<crate::prepared::shared::PreparationGate>>,
    processor: P,
}

// Guard the part of a callback that can mutate product history. Unwind or an
// early return leaves the activation failed without unwinding through a new
// boundary, reclaiming resources, or acquiring a lock.
struct ProcessorMutation<'a> {
    failed: &'a mut bool,
    #[cfg(feature = "shared-preparation")]
    shared_gate: Option<&'a crate::prepared::shared::PreparationGate>,
}

impl ProcessorMutation<'_> {
    fn complete(self) {
        *self.failed = false;
    }
}

impl Drop for ProcessorMutation<'_> {
    fn drop(&mut self) {
        #[cfg(feature = "shared-preparation")]
        if *self.failed
            && let Some(gate) = self.shared_gate
        {
            gate.close();
        }
    }
}

impl<P> ActiveRuntime<P> {
    fn check_process(&self) -> Result<(), InstanceProcessError> {
        if self.failed {
            return Err(InstanceProcessError::ActivationFailed);
        }
        Ok(())
    }

    fn invalidate_preparation(&mut self) {
        self.preparation = None;
        #[cfg(feature = "shared-preparation")]
        if let Some(gate) = &self.shared_preparation {
            gate.invalidate();
        }
    }

    #[cfg(feature = "shared-preparation")]
    fn close_preparation(&self) {
        if let Some(gate) = &self.shared_preparation {
            gate.close();
        }
    }

    fn config<'a>(&'a self, schema: &'a ComponentSchema) -> ActivationConfig<'a> {
        ActivationConfig::new(
            self.process,
            AudioIoConfiguration::new(&self.audio_ports),
            schema,
        )
    }
}

/// Durable framework-owned runtime for one component instance.
///
/// The runtime owns one validated immutable [`ComponentSchema`], canonical base
/// parameter state derived from that schema, validated custom semantic state,
/// instance-lifetime held modulation input, and optionally an active processor/configuration. The component definition
/// itself remains outside this object and is borrowed for construction,
/// complete state admission, and activation.
pub struct InstanceRuntime<P>
where
    P: Processor,
{
    parameters: ParameterStore,
    modulation: Vec<f64>,
    custom_state: ValidatedCustomState,
    gesture_protocol: Option<GestureProtocol>,
    active: Option<ActiveRuntime<P>>,
}

#[cfg(feature = "shared-preparation")]
impl<P: Processor> Drop for InstanceRuntime<P> {
    fn drop(&mut self) {
        if let Some(active) = &self.active {
            active.close_preparation();
        }
    }
}

impl<P> InstanceRuntime<P>
where
    P: Processor,
{
    /// Return the desired held global amount, independently of durable base state.
    ///
    /// Amounts survive reset, reactivation, and state load, but are never saved.
    #[must_use]
    pub fn modulation(&self, parameter: ParameterIndex) -> Option<f64> {
        let position = usize::try_from(parameter.get()).ok()?;
        self.modulation.get(position).copied()
    }

    /// Replace a desired external modulation amount, active or inactive.
    ///
    /// Pending custom resources keep their frozen consumed controls until
    /// reactivation; this updates only the desired signal in that case.
    ///
    /// # Errors
    ///
    /// Returns [`ParameterEventValueError`] for unknown indices, parameters that
    /// did not opt in, or non-finite amounts. The signal is unchanged on failure.
    pub fn set_modulation(
        &mut self,
        parameter: ParameterIndex,
        amount: f64,
    ) -> Result<(), ParameterEventValueError> {
        let descriptor = self
            .parameters
            .descriptor(parameter)
            .ok_or(ParameterEventValueError::UnknownParameter(parameter))?;
        descriptor
            .validate_modulation_amount(amount)
            .map_err(ParameterEventValueError::InvalidValue)?;
        let position = usize::try_from(parameter.get())
            .map_err(|_| ParameterEventValueError::UnknownParameter(parameter))?;
        self.modulation[position] = amount;
        Ok(())
    }

    /// Return the immutable validated component schema owned by this instance.
    #[must_use]
    pub fn schema(&self) -> &ComponentSchema {
        &self.custom_state.schema
    }

    /// Return the immutable validated audio-port schema.
    #[must_use]
    pub fn audio_ports(&self) -> &[AudioPortDescriptor] {
        self.schema().audio_ports()
    }

    /// Resolve a stable audio-port key to its dense schema-local index.
    #[must_use]
    pub fn audio_port_index(&self, key: &AudioPortKey) -> Option<AudioPortIndex> {
        self.schema().audio_port_index(key)
    }

    /// Return the immutable validated event-port schema.
    #[must_use]
    pub fn event_ports(&self) -> &[EventPortDescriptor] {
        self.schema().event_ports()
    }

    /// Resolve a stable event-port key to the schema-local dense index.
    #[must_use]
    pub fn event_port_index(&self, key: &EventPortKey) -> Option<EventPortIndex> {
        self.schema().event_port_index(key)
    }

    /// Return durable desired base/control values.
    ///
    /// While custom-state reactivation is pending, DSP instead borrows the
    /// frozen pre-load projection; these values remain the saveable replacement.
    #[must_use]
    pub const fn parameters(&self) -> &ParameterStore {
        &self.parameters
    }

    /// Mutably synchronize external base values, without outbound notifications.
    ///
    /// This low-level external/backend path does not begin/end gestures or
    /// produce local intent. Use [`Self::controls`] for local product edits and
    /// explicit notification effects. Successful plain writes, even equal ones,
    /// still clear normalized provenance.
    ///
    /// Cross-thread adapters must synchronize before entering this single-owner
    /// semantic store; this method itself does not make the runtime `Sync`.
    /// Descriptor domains define independently valid parameter values. Coupled
    /// structural values belong together in custom state and change through
    /// complete state replacement. During a pending custom-state restart, edits
    /// affect desired state, not frozen DSP.
    /// The returned view cannot replace the immutable schema:
    ///
    /// ```compile_fail
    /// use chassis_runtime::{parameters::ParameterStore, runtime::{BoundComponent, Component, Processor}};
    /// struct Dsp;
    /// impl Processor for Dsp {}
    /// struct Definition;
    /// impl Component for Definition {
    ///     type Processor = Dsp;
    ///     type ActivationError = core::convert::Infallible;
    ///     fn schema(&self) -> Result<chassis_runtime::schema::ComponentSchema, chassis_runtime::schema::ComponentSchemaError> {
    ///         chassis_runtime::schema::ComponentSchema::stereo_effect(vec![])
    ///     }
    ///     fn activate(&self, _: &chassis_runtime::process::ActivationConfig<'_>, _: &ParameterStore, _: &[chassis_runtime::state::StateEntry]) -> Result<Dsp, Self::ActivationError> { Ok(Dsp) }
    /// }
    /// let definition = BoundComponent::new(Definition).unwrap();
    /// let mut runtime = definition.instantiate();
    /// *runtime.parameters_mut() = ParameterStore::new(&[]).unwrap();
    /// ```
    pub fn parameters_mut(&mut self) -> ParameterValuesMut<'_> {
        self.parameters.values_mut()
    }

    /// Borrow the synchronous headless control protocol, active or inactive.
    ///
    /// NON-REALTIME: first access provisions optional gesture metadata. This
    /// exposes desired parameters, not mutable DSP. Returned notification effects
    /// are not delivered; the embedding owns ordered delivery outside this borrow.
    /// Unused controls add no queue, callback scan or observation work.
    pub fn controls(&mut self) -> ParameterControls<'_> {
        let protocol = self.gesture_protocol.get_or_insert_with(|| {
            GestureProtocol::new(self.custom_state.schema.parameters().len())
        });
        ParameterControls::new(&mut self.parameters, protocol)
    }

    /// Read one coherent latest desired base/provenance/gesture snapshot.
    ///
    /// This allocates nothing, invokes no author hook, and does not initialize
    /// control metadata or produce an edit. It is not a history of automation.
    ///
    /// # Errors
    /// Rejects an unknown schema-local parameter index.
    pub fn control_observation(
        &self,
        parameter: ParameterIndex,
    ) -> Result<ControlObservation, ControlError> {
        controls::observe(&self.parameters, self.gesture_protocol.as_ref(), parameter)
    }

    /// Return the durable validated non-parameter semantic state entries.
    ///
    /// Entries are kept in canonical key order. Mutation is intentionally not
    /// exposed as an unrestricted slice; complete state replacement validates a
    /// candidate parameter/custom generation before publishing either half.
    #[must_use]
    pub fn custom_state(&self) -> &[StateEntry] {
        self.custom_state.entries()
    }

    /// Return whether the instance currently owns an active processor.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.active.is_some()
    }

    /// Check whether the owned activation is usable without entering product code.
    ///
    /// A failed run is still active for metadata, ownership and deactivation.
    ///
    /// # Errors
    ///
    /// Returns [`InstanceLifecycleError::NotActive`] when inactive or
    /// [`InstanceLifecycleError::ActivationFailed`] when the run has ended.
    pub fn check_processing(&self) -> Result<(), InstanceLifecycleError> {
        match &self.active {
            None => Err(InstanceLifecycleError::NotActive),
            Some(active) if active.failed => Err(InstanceLifecycleError::ActivationFailed),
            Some(_) => Ok(()),
        }
    }

    /// Return the current activation configuration when active.
    #[must_use]
    pub fn active_config(&self) -> Option<ActivationConfig<'_>> {
        self.active
            .as_ref()
            .map(|active| active.config(self.schema()))
    }

    /// Return the activation-owned dense audio configuration when active.
    #[must_use]
    pub fn active_audio(&self) -> Option<&ResolvedAudioIoConfiguration> {
        self.active.as_ref().map(|active| &active.resolved_audio)
    }

    /// Return the latency captured for the current activation.
    #[must_use]
    pub fn active_latency(&self) -> Option<LatencySamples> {
        self.active.as_ref().map(|active| active.latency)
    }

    /// Return the most recently completed active tail snapshot.
    ///
    /// Activation initializes it; successful processing/reset refresh it.
    /// Failed validation or a product panic does not publish a replacement.
    #[must_use]
    pub fn active_tail(&self) -> Option<TailLength> {
        self.active.as_ref().map(|active| active.tail)
    }

    /// Whether active resources require replacement through a new activation.
    ///
    /// Accepted custom-state changes request restart immediately. This runtime
    /// request remains set until deactivation, even if later loads restore the
    /// previous state. A restart requested by DSP is latched on successful block
    /// completion. This query never enters the processor. Incoming base automation
    /// is checked but withheld while custom resources are frozen; accepted
    /// modulation still updates the desired held input for reactivation.
    /// An ended activation does not report a normal restart request.
    #[must_use]
    pub fn restart_requested(&self) -> bool {
        self.active.as_ref().is_some_and(|active| {
            !active.failed && (active.frozen_controls.is_some() || active.restart_requested)
        })
    }

    /// Activate this instance after validating the component generation and accepted I/O layout.
    ///
    /// The component receives the runtime's current complete validated semantic
    /// state during preparation, so state loaded before activation can affect
    /// precomputed DSP resources without moving persistent authority into the
    /// processor. The processor's reported latency is captured after successful
    /// construction and remains fixed for the lifetime of this activation.
    ///
    /// # Errors
    ///
    /// Returns [`ActivateError::AlreadyActive`] if already active,
    /// [`ActivateError::ComponentBindingMismatch`] if given a different definition
    /// binding, [`ActivateError::InvalidAudioIo`] for malformed configuration,
    /// [`ActivateError::AudioChannelCapacity`] if topology validation scratch
    /// cannot be prepared, or [`ActivateError::Product`] when product preparation fails.
    pub fn activate<C>(
        &mut self,
        component: &BoundComponent<C>,
        process: ProcessConfig,
        audio_io: AudioIoConfiguration<'_>,
    ) -> Result<(), ActivateError<C::ActivationError>>
    where
        C: Component<Processor = P>,
    {
        if self.active.is_some() {
            return Err(ActivateError::AlreadyActive);
        }

        if !Arc::ptr_eq(&self.custom_state.schema, &component.defaults.custom.schema) {
            return Err(ActivateError::ComponentBindingMismatch);
        }
        let component = component.definition();

        let resolved_audio = audio_io
            .resolve(self.schema().audio_ports())
            .map_err(ActivateError::InvalidAudioIo)?;
        if !self.schema().audio_io_policy().accepts(audio_io) {
            return Err(ActivateError::UnsupportedAudioIo);
        }
        let audio_buffers = AudioBufferValidation::new(&resolved_audio)
            .map_err(|()| ActivateError::AudioChannelCapacity)?;
        let audio_ports = audio_io.ports().to_vec();
        let config = ActivationConfig::new(
            process,
            AudioIoConfiguration::new(&audio_ports),
            self.schema(),
        );
        let processor = component
            .activate(&config, &self.parameters, self.custom_state.entries())
            .map_err(ActivateError::Product)?;
        let latency = processor.latency();
        let tail = processor.tail();
        self.active = Some(ActiveRuntime {
            process,
            audio_ports,
            resolved_audio,
            audio_buffers,
            latency,
            tail,
            failed: false,
            restart_requested: false,
            frozen_controls: None,
            preparation: None,
            #[cfg(feature = "shared-preparation")]
            shared_preparation: None,
            processor,
        });
        Ok(())
    }

    /// Reset transient DSP history while preserving durable base state.
    ///
    /// # Errors
    ///
    /// Returns [`InstanceLifecycleError::NotActive`] when inactive or
    /// [`InstanceLifecycleError::ActivationFailed`] after a prior failure.
    ///
    /// # Panics
    ///
    /// A panic from the reset or tail hook ends the activation and propagates.
    pub fn reset(&mut self) -> Result<(), InstanceLifecycleError> {
        let active = self
            .active
            .as_mut()
            .ok_or(InstanceLifecycleError::NotActive)?;
        if active.failed {
            return Err(InstanceLifecycleError::ActivationFailed);
        }
        active.invalidate_preparation();
        active.failed = true;
        let mutation = ProcessorMutation {
            failed: &mut active.failed,
            #[cfg(feature = "shared-preparation")]
            shared_gate: active.shared_preparation.as_deref(),
        };
        active.processor.reset();
        active.tail = active.processor.tail();
        mutation.complete();
        Ok(())
    }

    /// Process left and right in place, without allocating or copying samples.
    /// Pass a pair of arrays, slices or vectors. Custom `AsMut` implementations
    /// must also be realtime-safe when used on the audio thread.
    ///
    /// Both slices must match the context's frame count exactly. The active audio
    /// topology must be one main stereo input and one main stereo output. Use
    /// [`Self::process`] for a sidechain, separate buffers or other layouts.
    ///
    /// # Errors
    /// Returns [`AudioEndpointError::NotStereoEffect`] inside
    /// [`InstanceProcessError::InvalidAudioEndpoint`] for incompatible audio I/O,
    /// or the same lifecycle, block and DSP errors as [`Self::process`].
    pub fn process_stereo_in_place<S>(
        &mut self,
        context: ProcessContext<'_>,
        [left, right]: &mut [impl AsMut<[S]>; 2],
    ) -> Result<(), InstanceProcessError>
    where
        P: Process<S>,
    {
        let active = self
            .active
            .as_ref()
            .ok_or(InstanceProcessError::NotActive)?;
        active.check_process()?;
        let (input, output) =
            active
                .audio_buffers
                .stereo_pair
                .ok_or(InstanceProcessError::InvalidAudioEndpoint(
                    AudioEndpointError::NotStereoEffect,
                ))?;
        let mut channels = [(0, left.as_mut()), (1, right.as_mut())].map(|(channel, samples)| {
            ChannelBuffer::InPlace {
                input: InputEndpoint::new(input, channel),
                output: OutputEndpoint::new(output, channel),
                samples,
            }
        });
        self.process(
            context.parameter_events().frame_count(),
            context,
            &mut channels,
        )
    }

    /// Process one materialized channel slice through the active processor.
    ///
    /// This slice entry point wraps the slice in [`ChannelBufferSlice`]
    /// and delegates to [`Self::process_source`]. It performs no allocation.
    ///
    /// # Errors
    ///
    /// Returns the same lifecycle, validation and product errors as
    /// [`Self::process_source`].
    pub fn process<S>(
        &mut self,
        frame_count: u32,
        context: ProcessContext<'_>,
        buffers: &mut [ChannelBuffer<'_, S>],
    ) -> Result<(), InstanceProcessError>
    where
        P: Process<S>,
    {
        let mut source = ChannelBufferSlice::new(buffers);
        self.process_source(frame_count, context, &mut source)
    }

    /// Process one allocation-free safe buffer source through the active processor.
    ///
    /// The runtime validates unique, complete endpoint coverage and
    /// identity/direction/channel legality against the activation-owned dense
    /// audio configuration before product DSP. Source-
    /// specific raw-pointer/alias proofs still belong to adapters/embeddings.
    /// Outside the pending custom-state gate, successful processing retains final
    /// automation endpoints for the next block, state export, and reactivation.
    /// While gated, DSP uses frozen base/modulation controls and no parameter
    /// trajectories. Valid modulation endpoints still update the desired held
    /// signal for reactivation; base endpoints are withheld. Validation
    /// failure, a product error, or a processor panic retains no endpoints.
    /// Control edits require exclusive runtime access; a subsequent edit overrides
    /// completed automation.
    ///
    /// # Errors
    ///
    /// Returns [`InstanceProcessError::NotActive`] when inactive,
    /// [`InstanceProcessError::InvalidAudioEndpoint`] for endpoint/configuration
    /// mismatches, [`InstanceProcessError::InvalidBlock`] for callback
    /// shape/parameter failures, [`InstanceProcessError::InvalidNoteEvents`], or
    /// [`InstanceProcessError::InvalidMidiEvents`] for incompatible event-port
    /// capabilities. Product failure returns
    /// [`InstanceProcessError::Processor`] before querying tail or retaining any
    /// endpoints. The activation ends and further blocks return
    /// [`InstanceProcessError::ActivationFailed`]. Preflight rejection does not
    /// end the activation.
    ///
    /// # Panics
    ///
    /// Panics during product processing or its metadata hooks end the activation
    /// without retaining endpoints. They propagate to the caller; a deployment
    /// must contain them at its foreign-function boundary.
    pub fn process_source<S>(
        &mut self,
        frame_count: u32,
        context: ProcessContext<'_>,
        source: &mut dyn ProcessBufferSource<S>,
    ) -> Result<(), InstanceProcessError>
    where
        P: Process<S>,
    {
        self.process_source_impl::<S, fn(&mut P)>(frame_count, context, source, None, None)
    }

    /// Process with one caller-owned bounded sink for all output families.
    ///
    /// # Errors
    /// Returns the same validation/product errors as [`Self::process_source`].
    /// A product error retains neither completed tail nor base/modulation
    /// endpoints. Audio, output events, and processor history may already have
    /// changed. Deactivate before starting a new run.
    pub fn process_source_with_output<S>(
        &mut self,
        frame_count: u32,
        context: ProcessContext<'_>,
        source: &mut dyn ProcessBufferSource<S>,
        sink: &mut dyn EventSink,
    ) -> Result<(), InstanceProcessError>
    where
        P: Process<S>,
    {
        self.process_source_impl::<S, fn(&mut P)>(frame_count, context, source, Some(sink), None)
    }

    fn process_source_impl<'source, S, Install>(
        &mut self,
        frame_count: u32,
        context: ProcessContext<'_>,
        source: &'source mut dyn ProcessBufferSource<S>,
        mut sink: Option<&'source mut dyn EventSink>,
        mut replacement: Option<(&mut ValidatedState, Install)>,
    ) -> Result<(), InstanceProcessError>
    where
        P: Process<S>,
        Install: FnOnce(&mut P),
    {
        let Self {
            parameters,
            custom_state,
            gesture_protocol,
            modulation,
            active,
        } = self;
        let active = active.as_mut().ok_or(InstanceProcessError::NotActive)?;
        active.check_process()?;
        let ActiveRuntime {
            process,
            audio_ports,
            resolved_audio,
            audio_buffers,
            latency: _,
            tail,
            failed,
            restart_requested,
            frozen_controls,
            preparation,
            #[cfg(feature = "shared-preparation")]
            shared_preparation,
            processor,
        } = active;

        let frames = ProcessBlock::<S>::validate_context(*process, frame_count, context)
            .map_err(InstanceProcessError::InvalidBlock)?;
        audio_buffers.validate(source, resolved_audio, frames)?;

        let schema = &custom_state.schema;
        replacement
            .as_mut()
            .map_or(&mut *parameters, |(candidate, _)| &mut candidate.parameters)
            .validate_events(context.original_parameter_events())
            .map_err(ProcessBlockError::InvalidParameterEvents)
            .map_err(InstanceProcessError::InvalidBlock)?;
        context
            .note_events()
            .validate_ports(schema.event_ports())
            .map_err(InstanceProcessError::InvalidNoteEvents)?;
        context
            .midi_events()
            .validate_ports(schema.event_ports())
            .map_err(InstanceProcessError::InvalidMidiEvents)?;

        *failed = true;
        let mutation = ProcessorMutation {
            failed,
            #[cfg(feature = "shared-preparation")]
            shared_gate: shared_preparation.as_deref(),
        };
        // All admission has succeeded against the selected store. Return the
        // displaced generation in the caller's packet rather than dropping it.
        if let Some((candidate, install)) = replacement {
            install(processor);
            mem::swap(parameters, &mut candidate.parameters);
            mem::swap(custom_state, &mut candidate.custom);
            *preparation = None;
            if let Some(protocol) = gesture_protocol {
                protocol.invalidate_changes();
            }
        }
        // While custom resources are stale, even otherwise-valid automation can
        // refer to the replacement resources. Keep the first pre-load base state
        // and withhold trajectories; do not let old DSP complete into pending state.
        let dsp_context = if frozen_controls.is_some() {
            context.without_parameter_events()
        } else {
            context
        };
        let (dsp_parameters, dsp_modulation) = match frozen_controls {
            Some(frozen) => (&frozen.parameters, frozen.modulation.as_slice()),
            None => (&*parameters, modulation.as_slice()),
        };
        let config = ActivationConfig::new(
            *process,
            AudioIoConfiguration::new(audio_ports),
            &custom_state.schema,
        );
        let mut block = ProcessBlock::from_validated(
            &config,
            dsp_parameters,
            dsp_modulation,
            frame_count,
            dsp_context,
            source,
        );
        block.preparation = *preparation;
        #[cfg(feature = "shared-preparation")]
        {
            block.shared_preparation = shared_preparation.is_some();
        }
        if let Some(sink) = &mut sink {
            block.set_event_sink(Some(&mut **sink));
        }
        processor
            .process(&mut block)
            .map_err(InstanceProcessError::Processor)?;
        let completed_tail = processor.tail();
        if frozen_controls.is_none() {
            *restart_requested = *restart_requested || processor.restart_requested();
            parameters.retain_automation_endpoints(context.parameter_events());
        }
        retain_modulation_endpoints(modulation, context.parameter_events());
        *tail = completed_tail;
        mutation.complete();
        Ok(())
    }

    /// Deactivate while preserving durable state and held external modulation.
    ///
    /// The processor is destroyed in the caller's domain only after the caller
    /// has ended all process/reset borrows. The owned inactive I/O configuration
    /// activation-scoped latency, and frozen control projection are dropped
    /// with the active resources and can be replaced on reactivation.
    ///
    /// # Errors
    ///
    /// Returns [`InstanceLifecycleError::NotActive`] when already inactive.
    pub fn deactivate(&mut self) -> Result<(), InstanceLifecycleError> {
        let active = self
            .active
            .take()
            .ok_or(InstanceLifecycleError::NotActive)?;
        #[cfg(feature = "shared-preparation")]
        active.close_preparation();
        drop(active.processor);
        Ok(())
    }
}

fn retain_modulation_endpoints(modulation: &mut [f64], events: ParameterEvents<'_>) {
    // Held external input survives a custom-state load, even while old DSP
    // consumes a frozen snapshot.
    for event in events.iter() {
        if let ParameterEventChange::Modulate { amount } = event.change() {
            let position = usize::try_from(event.parameter().get())
                .expect("validated parameter index fits usize");
            modulation[position] = amount;
        }
    }
}
