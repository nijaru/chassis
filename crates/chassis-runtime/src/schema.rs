//! Coherent immutable component schema and semantic state identity.
//!
//! [`SemanticSchema`] validates control metadata without an execution model.
//! [`ComponentSchema`] adds audio and event topology. Both use dense local
//! indices derived from the same validated descriptors.

use core::fmt;
use std::{string::String, sync::Arc, vec::Vec};

use crate::{
    audio::{
        AudioIoConfigurationError, AudioIoConfigurationSpec, AudioIoPolicy, AudioIoPolicyError,
        AudioPortDescriptor, AudioPortIndex, AudioPortKey, AudioPortRole,
        DEFAULT_EFFECT_CONFIGURATION_PORTS, DEFAULT_EFFECT_PORTS, audio_port_index,
        validate_audio_port_schema,
    },
    events::{
        EventPortDescriptor, EventPortIndex, EventPortKey, EventPortSchemaError, event_port_index,
        validate_event_port_schema,
    },
    parameters::{
        ParameterDefinitionError, ParameterDescriptor, ParameterIndex, ParameterLimits,
        ParameterSchema, ParameterStore, ParameterStoreError,
    },
};

/// Stable semantic identity for one Chassis component's persistent state.
///
/// Deployment identities such as CLAP IDs, VST3 class IDs, AU subtype codes, or
/// application bundle IDs are separate projections and must not become this
/// identity accidentally.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ComponentId(String);

impl ComponentId {
    /// Construct a stable semantic component identity.
    ///
    /// IDs are non-empty and may not contain whitespace or control characters.
    /// Reverse-domain strings are recommended for independently distributed
    /// components but are not required by core.
    ///
    /// # Errors
    ///
    /// Returns [`ComponentIdError`] when the identity is empty or contains
    /// whitespace/control characters.
    pub fn new(value: impl Into<String>) -> Result<Self, ComponentIdError> {
        let value = value.into();
        if value.is_empty() {
            return Err(ComponentIdError::Empty);
        }
        if let Some(character) = value.chars().find(|character| character.is_whitespace()) {
            return Err(ComponentIdError::Whitespace(character));
        }
        if let Some(character) = value.chars().find(|character| character.is_control()) {
            return Err(ComponentIdError::Control(character));
        }
        Ok(Self(value))
    }

    /// Return the canonical identity text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Consume the identity and return its text.
    #[must_use]
    pub fn into_string(self) -> String {
        self.0
    }
}

impl AsRef<str> for ComponentId {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Display for ComponentId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Invalid semantic component identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComponentIdError {
    /// Identity was empty.
    Empty,
    /// Identity contained whitespace.
    Whitespace(char),
    /// Identity contained a control character.
    Control(char),
}

impl fmt::Display for ComponentIdError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => formatter.write_str("component identity is empty"),
            Self::Whitespace(character) => write!(
                formatter,
                "component identity contains whitespace {character:?}"
            ),
            Self::Control(character) => write!(
                formatter,
                "component identity contains control character {character:?}"
            ),
        }
    }
}

impl std::error::Error for ComponentIdError {}

/// Version of the component's semantic persistent-state schema.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StateSchemaVersion(u32);

impl StateSchemaVersion {
    /// Construct a state-schema version.
    #[must_use]
    pub const fn new(value: u32) -> Self {
        Self(value)
    }

    /// Return the numeric schema version.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// Stable semantic state identity owned by one component schema.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct StateIdentity {
    component: ComponentId,
    schema_version: StateSchemaVersion,
}

impl StateIdentity {
    /// Construct one semantic state identity/version pair.
    #[must_use]
    pub const fn new(component: ComponentId, schema_version: StateSchemaVersion) -> Self {
        Self {
            component,
            schema_version,
        }
    }

    /// Return the stable semantic component identity.
    #[must_use]
    pub const fn component(&self) -> &ComponentId {
        &self.component
    }

    /// Return the semantic state-schema version.
    #[must_use]
    pub const fn schema_version(&self) -> StateSchemaVersion {
        self.schema_version
    }
}

/// Stable identity and validated controls, independent of ports and execution.
/// A missing identity allows transient controls but not persistence.
#[derive(Debug, Clone, PartialEq)]
pub struct SemanticSchema {
    identity: Option<StateIdentity>,
    parameters: Arc<ParameterSchema>,
}

impl SemanticSchema {
    /// Validate descriptors once, before constructing any mutable state.
    ///
    /// # Errors
    /// Rejects invalid or duplicate descriptors and exceeded parameter limits.
    pub fn new(
        identity: Option<StateIdentity>,
        parameters: Vec<ParameterDescriptor>,
    ) -> Result<Self, ParameterStoreError> {
        let parameters = ParameterSchema::new(parameters, ParameterLimits::default())?;
        Ok(Self {
            identity,
            parameters: Arc::new(parameters),
        })
    }

    /// Persistence identity, when present.
    #[must_use]
    pub const fn state_identity(&self) -> Option<&StateIdentity> {
        self.identity.as_ref()
    }

    /// Descriptors in dense local order.
    #[must_use]
    pub fn parameters(&self) -> &[ParameterDescriptor] {
        self.parameters.descriptors()
    }

    pub(crate) fn default_parameters(&self) -> ParameterStore {
        ParameterStore::from_schema(Arc::clone(&self.parameters))
    }

    /// Resolve a stable parameter key to its dense schema-local index.
    #[must_use]
    pub fn parameter_index(&self, key: impl AsRef<str>) -> Option<ParameterIndex> {
        self.parameters.index(key.as_ref())
    }

    /// Return the parameter descriptor at one dense schema-local index.
    #[must_use]
    pub fn parameter(&self, index: ParameterIndex) -> Option<&ParameterDescriptor> {
        self.parameters.descriptor(index)
    }
}

/// One immutable audio component generation, including its semantic schema.
///
/// The schema owns setup-domain metadata so dynamically constructed components
/// are not forced to rely on Rust declaration order as compatibility identity.
/// Audio/event keys and labels may borrow static data or own runtime metadata;
/// processing uses dense indices rather than those strings.
///
/// [`Self::new`] establishes persistence identity. [`Self::unidentified`] supports
/// transient components that do not export/load semantic state; persistence
/// operations reject a missing identity rather than accepting one from a caller.
#[derive(Debug, Clone, PartialEq)]
pub struct ComponentSchema {
    semantics: SemanticSchema,
    audio_ports: Vec<AudioPortDescriptor>,
    audio_io_policy: AudioIoPolicy,
    event_ports: Vec<EventPortDescriptor>,
}

impl ComponentSchema {
    /// Construct and validate one complete identified immutable schema.
    ///
    /// # Errors
    ///
    /// Returns [`ComponentSchemaError`] when the audio, event, or parameter
    /// schema is invalid.
    pub fn new(
        id: ComponentId,
        state_schema: StateSchemaVersion,
        audio_ports: Vec<AudioPortDescriptor>,
        audio_io_policy: AudioIoPolicy,
        event_ports: Vec<EventPortDescriptor>,
        parameters: Vec<ParameterDescriptor>,
    ) -> Result<Self, ComponentSchemaError> {
        Self::build(
            Some(StateIdentity::new(id, state_schema)),
            audio_ports,
            audio_io_policy,
            event_ports,
            parameters,
        )
    }

    /// Construct a validated schema without semantic state identity.
    ///
    /// Use for transient/embedded components without persistent state. Runtime
    /// state export/load rejects these schemas; adapters requiring persistence
    /// identity must reject them during setup.
    ///
    /// # Errors
    ///
    /// Returns [`ComponentSchemaError`] when the audio, event, or parameter
    /// schema is invalid.
    pub fn unidentified(
        audio_ports: Vec<AudioPortDescriptor>,
        audio_io_policy: AudioIoPolicy,
        event_ports: Vec<EventPortDescriptor>,
        parameters: Vec<ParameterDescriptor>,
    ) -> Result<Self, ComponentSchemaError> {
        Self::build(None, audio_ports, audio_io_policy, event_ports, parameters)
    }

    /// Construct the conventional stereo-effect schema with optional sidechain.
    ///
    /// This is an authoring convenience above neutral core semantics; components
    /// with different audio/event I/O construct their schema explicitly.
    ///
    /// # Errors
    ///
    /// Returns [`ComponentSchemaError`] when the supplied parameter schema is invalid.
    pub fn stereo_effect(
        parameters: Vec<ParameterDescriptor>,
    ) -> Result<Self, ComponentSchemaError> {
        Self::unidentified(
            DEFAULT_EFFECT_PORTS.to_vec(),
            AudioIoPolicy::stereo_effect(),
            Vec::new(),
            parameters,
        )
    }

    /// One stereo main input and output with persistent state and no other ports.
    /// Use [`Self::stereo_effect_with_state`] to also allow an optional sidechain.
    ///
    /// # Errors
    /// Returns [`ComponentSchemaError`] for invalid parameter schemas.
    pub fn stereo_main_with_state(
        id: ComponentId,
        state_schema: StateSchemaVersion,
        parameters: Vec<ParameterDescriptor>,
    ) -> Result<Self, ComponentSchemaError> {
        Self::new(
            id,
            state_schema,
            DEFAULT_EFFECT_PORTS
                .iter()
                .filter(|port| port.role == AudioPortRole::Main)
                .cloned()
                .collect(),
            AudioIoPolicy::enumerated(vec![AudioIoConfigurationSpec::new(
                DEFAULT_EFFECT_CONFIGURATION_PORTS.to_vec(),
            )]),
            Vec::new(),
            parameters,
        )
    }

    /// Construct a conventional stereo-effect schema with semantic state identity.
    ///
    /// # Errors
    ///
    /// Returns [`ComponentSchemaError`] when the supplied parameter schema is invalid.
    pub fn stereo_effect_with_state(
        id: ComponentId,
        state_schema: StateSchemaVersion,
        parameters: Vec<ParameterDescriptor>,
    ) -> Result<Self, ComponentSchemaError> {
        Self::new(
            id,
            state_schema,
            DEFAULT_EFFECT_PORTS.to_vec(),
            AudioIoPolicy::stereo_effect(),
            Vec::new(),
            parameters,
        )
    }

    fn build(
        state_identity: Option<StateIdentity>,
        audio_ports: Vec<AudioPortDescriptor>,
        audio_io_policy: AudioIoPolicy,
        event_ports: Vec<EventPortDescriptor>,
        parameters: Vec<ParameterDescriptor>,
    ) -> Result<Self, ComponentSchemaError> {
        let semantics = SemanticSchema::new(state_identity, parameters)
            .map_err(ComponentSchemaError::Parameters)?;
        Self::from_semantics(semantics, audio_ports, audio_io_policy, event_ports)
    }

    /// Attach audio execution metadata without rebuilding validated controls.
    /// This does not admit state or confer authority to activate an instance.
    ///
    /// # Errors
    /// Rejects invalid port schemas or an incompatible audio policy.
    pub fn from_semantics(
        semantics: SemanticSchema,
        audio_ports: Vec<AudioPortDescriptor>,
        audio_io_policy: AudioIoPolicy,
        event_ports: Vec<EventPortDescriptor>,
    ) -> Result<Self, ComponentSchemaError> {
        validate_audio_port_schema(&audio_ports).map_err(ComponentSchemaError::AudioPorts)?;
        audio_io_policy
            .validate_for_ports(&audio_ports)
            .map_err(ComponentSchemaError::AudioIoPolicy)?;
        validate_event_port_schema(&event_ports).map_err(ComponentSchemaError::EventPorts)?;
        Ok(Self {
            semantics,
            audio_ports,
            audio_io_policy,
            event_ports,
        })
    }

    /// Domain-independent identity and controls of this generation.
    #[must_use]
    pub const fn semantics(&self) -> &SemanticSchema {
        &self.semantics
    }

    /// Return semantic state identity, if this component supports persistence.
    #[must_use]
    pub const fn state_identity(&self) -> Option<&StateIdentity> {
        self.semantics.state_identity()
    }

    /// Return the immutable audio-port schema.
    #[must_use]
    pub fn audio_ports(&self) -> &[AudioPortDescriptor] {
        &self.audio_ports
    }

    /// Return the immutable whole-component audio I/O policy.
    #[must_use]
    pub const fn audio_io_policy(&self) -> &AudioIoPolicy {
        &self.audio_io_policy
    }

    /// Return the immutable event-port schema.
    #[must_use]
    pub fn event_ports(&self) -> &[EventPortDescriptor] {
        &self.event_ports
    }

    /// Return the immutable parameter schema.
    #[must_use]
    pub fn parameters(&self) -> &[ParameterDescriptor] {
        self.semantics.parameters()
    }

    /// Resolve a stable audio-port key to its dense schema-local index.
    #[must_use]
    pub fn audio_port_index(&self, key: &AudioPortKey) -> Option<AudioPortIndex> {
        audio_port_index(&self.audio_ports, key)
    }

    /// Resolve a stable event-port key to its dense schema-local index.
    #[must_use]
    pub fn event_port_index(&self, key: &EventPortKey) -> Option<EventPortIndex> {
        event_port_index(&self.event_ports, key)
    }

    /// Resolve a stable parameter key to its dense schema-local index.
    #[must_use]
    pub fn parameter_index(&self, key: impl AsRef<str>) -> Option<ParameterIndex> {
        self.semantics.parameter_index(key)
    }

    /// Return the parameter descriptor at one dense schema-local index.
    #[must_use]
    pub fn parameter(&self, index: ParameterIndex) -> Option<&ParameterDescriptor> {
        self.semantics.parameter(index)
    }
}

/// Invalid complete component schema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComponentSchemaError {
    /// Audio-port schema is invalid.
    AudioPorts(AudioIoConfigurationError),
    /// Whole-component audio I/O policy is invalid for the declared ports.
    AudioIoPolicy(AudioIoPolicyError),
    /// Event-port schema is invalid.
    EventPorts(EventPortSchemaError),
    /// Parameter schema is invalid.
    Parameters(ParameterStoreError),
}

impl From<ParameterDefinitionError> for ComponentSchemaError {
    fn from(error: ParameterDefinitionError) -> Self {
        Self::Parameters(ParameterStoreError::InvalidDefinition(error))
    }
}

impl fmt::Display for ComponentSchemaError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AudioPorts(error) => write!(formatter, "invalid audio ports: {error}"),
            Self::AudioIoPolicy(error) => write!(formatter, "invalid audio I/O policy: {error}"),
            Self::EventPorts(error) => write!(formatter, "invalid event ports: {error}"),
            Self::Parameters(error) => write!(formatter, "invalid parameters: {error}"),
        }
    }
}

impl std::error::Error for ComponentSchemaError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::AudioPorts(error) => Some(error),
            Self::AudioIoPolicy(error) => Some(error),
            Self::EventPorts(error) => Some(error),
            Self::Parameters(error) => Some(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{AudioPortIndex, DEFAULT_EFFECT_PORTS, MAIN_INPUT};
    use crate::events::{EventDialect, EventPortDirection};
    use crate::parameters::ParameterDescriptor;

    const NOTE_DIALECTS: &[EventDialect] = &[EventDialect::Notes];

    #[test]
    fn coherent_schema_resolves_dense_port_indices() {
        let note_key = EventPortKey::new("notes.in");
        let schema = ComponentSchema::new(
            ComponentId::new("org.nijaru.schema-probe").expect("component id is valid"),
            StateSchemaVersion::new(1),
            DEFAULT_EFFECT_PORTS.to_vec(),
            AudioIoPolicy::stereo_effect(),
            vec![EventPortDescriptor::new(
                note_key.clone(),
                "Notes",
                EventPortDirection::Input,
                NOTE_DIALECTS,
            )],
            vec![
                ParameterDescriptor::float("gain", "Gain", 0.0, 2.0, 1.0)
                    .expect("parameter is valid"),
            ],
        )
        .expect("component schema is valid");

        let identity = schema.state_identity().expect("identified schema");
        assert_eq!(identity.component().as_str(), "org.nijaru.schema-probe");
        assert_eq!(identity.schema_version(), StateSchemaVersion::new(1));
        assert_eq!(
            schema.audio_port_index(&MAIN_INPUT),
            Some(AudioPortIndex::new(0))
        );
        assert_eq!(
            schema.event_port_index(&note_key),
            Some(EventPortIndex::new(0))
        );
        assert_eq!(schema.parameters().len(), 1);
    }

    #[test]
    fn unidentified_schema_is_explicitly_identity_free() {
        let schema = ComponentSchema::unidentified(
            DEFAULT_EFFECT_PORTS.to_vec(),
            AudioIoPolicy::stereo_effect(),
            vec![],
            vec![],
        )
        .expect("migration schema is valid");
        assert_eq!(schema.state_identity(), None);
    }

    #[test]
    fn component_identity_rejects_unstable_text() {
        assert_eq!(ComponentId::new(""), Err(ComponentIdError::Empty));
        assert_eq!(
            ComponentId::new("bad id"),
            Err(ComponentIdError::Whitespace(' '))
        );
    }
}
