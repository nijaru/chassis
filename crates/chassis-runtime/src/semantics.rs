//! Control-thread parameter state without audio ports, activation or a processor.
//! The caller owns custom validation and migrations. Audio bindings additionally
//! enforce generation provenance; standalone state is not an activation token.
use crate::{
    parameters::{
        ChoiceId, ParameterStore, ParameterStoreError, ParameterValue, ParameterValueError,
    },
    schema::SemanticSchema,
    state::{
        StateDecodeError, StateDocument, StateDocumentError, StateEncodeError, StateEntry,
        StateLimits, StateMigration, StateMigrationError, StateValue,
    },
};
use core::fmt;

/// Non-realtime component validation or migration failure.
///
/// Product errors are erased only at the control-domain policy boundary; they
/// never enter deterministic callbacks.
#[derive(Debug)]
pub enum ComponentStateError {
    /// A parameter-only component received nonempty custom state.
    UnsupportedCustomState,
    /// The component rejected custom state or a migration.
    Product(Box<dyn std::error::Error + Send + Sync>),
}

impl ComponentStateError {
    /// Retain a product-specific non-realtime failure and its source.
    pub fn new(error: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self::Product(Box::new(error))
    }
}

impl fmt::Display for ComponentStateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedCustomState => f.write_str("component does not support custom state"),
            Self::Product(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for ComponentStateError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::UnsupportedCustomState => None,
            Self::Product(error) => Some(error.as_ref()),
        }
    }
}

/// Failure while constructing or encoding complete instance state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateExportError {
    /// This component schema has no semantic persistence identity.
    MissingStateIdentity,
    /// Semantic document construction failed.
    Document(StateDocumentError),
    /// Bounded byte encoding failed.
    Encode(StateEncodeError),
}

impl fmt::Display for StateExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingStateIdentity => {
                f.write_str("component schema has no semantic state identity")
            }
            Self::Document(error) => write!(f, "could not construct state: {error}"),
            Self::Encode(error) => write!(f, "could not encode state: {error}"),
        }
    }
}

impl std::error::Error for StateExportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::MissingStateIdentity => None,
            Self::Document(error) => Some(error),
            Self::Encode(error) => Some(error),
        }
    }
}

/// Failure while admitting complete component defaults or replacement state.
#[derive(Debug)]
pub enum StateValidationError {
    /// This component schema has no semantic persistence identity.
    MissingStateIdentity,
    /// The document belongs to another component.
    ComponentIdentityMismatch {
        /// Expected component identity.
        expected: String,
        /// Actual document identity.
        actual: String,
    },
    /// A document applied without migration uses another schema version.
    SchemaVersionMismatch {
        /// Expected schema version.
        expected: u32,
        /// Actual document schema version.
        actual: u32,
    },
    /// Rebuilding the validated parameter schema failed.
    InvalidParameters(ParameterStoreError),
    /// The parameter namespace contains an unknown key.
    UnknownParameter(String),
    /// A parameter value fails conversion or descriptor validation.
    InvalidParameterValue {
        /// Stable parameter key.
        parameter: String,
        /// Specific domain/type failure.
        error: ParameterValueError,
    },
    /// A complete document omitted framework-managed parameters.
    IncompleteParameterState {
        /// Required parameter count.
        expected: usize,
        /// Supplied parameter count.
        actual: usize,
    },
    /// The supplied definition is not the binding that created the instance.
    ComponentBindingMismatch,
    /// Custom defaults contain invalid or duplicate entries.
    InvalidDefaults(StateDocumentError),
    /// Custom defaults cannot override descriptor-owned parameters.
    ReservedCustomKey(String),
    /// Component-defined complete-state validation failed.
    Product(ComponentStateError),
}

impl fmt::Display for StateValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingStateIdentity => {
                f.write_str("component schema has no semantic state identity")
            }
            Self::ComponentIdentityMismatch { expected, actual } => write!(
                f,
                "state component identity is {actual:?}, expected {expected:?}"
            ),
            Self::SchemaVersionMismatch { expected, actual } => {
                write!(f, "state schema version is {actual}, expected {expected}")
            }
            Self::InvalidParameters(error) => write!(f, "invalid parameters: {error}"),
            Self::UnknownParameter(key) => write!(f, "unknown parameter {key}"),
            Self::InvalidParameterValue { parameter, error } => {
                write!(f, "invalid value for parameter {parameter}: {error}")
            }
            Self::IncompleteParameterState { expected, actual } => write!(
                f,
                "parameter state contains {actual} parameters but {expected} are required"
            ),
            Self::ComponentBindingMismatch => {
                f.write_str("component binding did not create this instance")
            }
            Self::InvalidDefaults(error) => write!(f, "invalid custom defaults: {error}"),
            Self::ReservedCustomKey(key) => write!(f, "custom default uses reserved key {key}"),
            Self::Product(error) => write!(f, "invalid component state: {error}"),
        }
    }
}

impl std::error::Error for StateValidationError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidParameters(error) => Some(error),
            Self::InvalidParameterValue { error, .. } => Some(error),
            Self::InvalidDefaults(error) => Some(error),
            Self::Product(error) => Some(error),
            Self::MissingStateIdentity
            | Self::ComponentIdentityMismatch { .. }
            | Self::SchemaVersionMismatch { .. }
            | Self::UnknownParameter(_)
            | Self::IncompleteParameterState { .. }
            | Self::ComponentBindingMismatch
            | Self::ReservedCustomKey(_) => None,
        }
    }
}

/// Failure during bounded decode, adjacent migration, or complete validation.
#[derive(Debug)]
pub enum StateLoadError {
    /// The encoded state was malformed or exceeded its bounds.
    Decode(StateDecodeError),
    /// Component-schema migration failed before publication.
    Migration(StateMigrationError<ComponentStateError>),
    /// The complete candidate failed framework or component validation.
    Validation(StateValidationError),
}

impl fmt::Display for StateLoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Decode(error) => write!(f, "could not decode state: {error}"),
            Self::Migration(error) => write!(f, "could not migrate state: {error}"),
            Self::Validation(error) => write!(f, "could not validate state: {error}"),
        }
    }
}

impl std::error::Error for StateLoadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Decode(error) => Some(error),
            Self::Migration(error) => Some(error),
            Self::Validation(error) => Some(error),
        }
    }
}

/// Complete editable controls plus immutable validated custom data.
/// The schema cannot be detached or replaced through a mutable store.
pub struct SemanticState<'a> {
    schema: &'a SemanticSchema,
    pub(crate) parameters: ParameterStore,
    pub(crate) custom: Vec<StateEntry>,
}

impl SemanticState<'_> {
    /// Typed base values, in schema order.
    #[must_use]
    pub const fn parameters(&self) -> &ParameterStore {
        &self.parameters
    }

    /// Admitted custom entries, sorted by key.
    #[must_use]
    pub fn custom(&self) -> &[StateEntry] {
        &self.custom
    }

    /// Change one independently editable value.
    ///
    /// # Errors
    /// Rejects unknown keys and invalid values without changing the state.
    pub fn set(
        &mut self,
        key: impl AsRef<str>,
        value: ParameterValue,
    ) -> Result<(), ParameterStoreError> {
        self.parameters.set(key, value)
    }

    /// Export under the original schema identity.
    ///
    /// # Errors
    /// Rejects transient schemas or invalid documents.
    pub fn state_document(&self) -> Result<StateDocument, StateExportError> {
        state_document(self.schema, &self.parameters, &self.custom)
    }
}

impl SemanticSchema {
    /// Initialize descriptor defaults with a validated custom payload.
    /// The policy must allow independent edits of all declared controls.
    ///
    /// # Errors
    /// Rejects duplicate, reserved, malformed or policy-invalid custom entries.
    pub fn defaults(
        &self,
        mut custom: Vec<StateEntry>,
        validate: impl FnOnce(&[StateEntry]) -> Result<(), ComponentStateError>,
    ) -> Result<SemanticState<'_>, StateValidationError> {
        let parameters = self.default_parameters();
        for entry in &custom {
            entry
                .validate()
                .map_err(StateValidationError::InvalidDefaults)?;
            if entry.parameter_key().is_some() {
                return Err(StateValidationError::ReservedCustomKey(
                    entry.key().to_owned(),
                ));
            }
        }
        custom.sort_unstable_by(|left, right| left.key().as_bytes().cmp(right.key().as_bytes()));
        for pair in custom.windows(2) {
            if pair[0].key() == pair[1].key() {
                return Err(StateValidationError::InvalidDefaults(
                    StateDocumentError::DuplicateKey(pair[0].key().to_owned()),
                ));
            }
        }
        validate(&custom).map_err(StateValidationError::Product)?;

        Ok(SemanticState {
            schema: self,
            parameters,
            custom,
        })
    }

    fn parameter_state_candidate(
        &self,
        document: &StateDocument,
    ) -> Result<ParameterStore, StateValidationError> {
        let identity = self
            .state_identity()
            .ok_or(StateValidationError::MissingStateIdentity)?;
        check_identity(document, identity.component().as_str())?;
        if document.schema_version() != identity.schema_version().get() {
            return Err(StateValidationError::SchemaVersionMismatch {
                expected: identity.schema_version().get(),
                actual: document.schema_version(),
            });
        }
        let mut candidate = self.default_parameters();
        let mut actual = 0;
        for entry in document.entries() {
            let Some(key) = entry.parameter_key() else {
                continue;
            };
            if candidate.get(key).is_none() {
                return Err(StateValidationError::UnknownParameter(key.to_owned()));
            }
            let value = parameter_value(entry.value()).map_err(|error| {
                StateValidationError::InvalidParameterValue {
                    parameter: key.to_owned(),
                    error,
                }
            })?;
            candidate.set(key, value).map_err(|error| match error {
                ParameterStoreError::InvalidValue { parameter, error } => {
                    StateValidationError::InvalidParameterValue { parameter, error }
                }
                error => StateValidationError::InvalidParameters(error),
            })?;
            actual += 1;
        }
        let expected = self.parameters().len();
        if actual != expected {
            return Err(StateValidationError::IncompleteParameterState { expected, actual });
        }
        Ok(candidate)
    }

    /// Check identity, version and all parameters before custom policy.
    ///
    /// # Errors
    /// Rejects incomplete or invalid state. No live values are changed.
    pub fn admit_state(
        &self,
        document: &StateDocument,
        validate: impl FnOnce(&[StateEntry]) -> Result<(), ComponentStateError>,
    ) -> Result<SemanticState<'_>, StateValidationError> {
        let parameters = self.parameter_state_candidate(document)?;
        let mut custom: Vec<_> = document
            .entries()
            .iter()
            .filter(|entry| entry.parameter_key().is_none())
            .cloned()
            .collect();
        custom.sort_unstable_by(|left, right| left.key().as_bytes().cmp(right.key().as_bytes()));
        validate(&custom).map_err(StateValidationError::Product)?;

        Ok(SemanticState {
            schema: self,
            parameters,
            custom,
        })
    }

    /// Decode, check identity before migration, then admit the complete result.
    ///
    /// # Errors
    /// Reports the failed phase; no partial state is returned.
    pub fn decode_state(
        &self,
        bytes: &[u8],
        limits: StateLimits,
        migrations: &[&dyn StateMigration<Error = ComponentStateError>],
        validate: impl FnOnce(&[StateEntry]) -> Result<(), ComponentStateError>,
    ) -> Result<SemanticState<'_>, StateLoadError> {
        let identity = self.state_identity().ok_or(StateLoadError::Validation(
            StateValidationError::MissingStateIdentity,
        ))?;
        let document =
            StateDocument::decode_with_limits(bytes, limits).map_err(StateLoadError::Decode)?;
        check_identity(&document, identity.component().as_str())
            .map_err(StateLoadError::Validation)?;
        let document = document
            .migrate_to(identity.schema_version().get(), migrations)
            .map_err(StateLoadError::Migration)?;

        self.admit_state(&document, validate)
            .map_err(StateLoadError::Validation)
    }
}

pub(crate) fn state_document(
    schema: &SemanticSchema,
    parameters: &ParameterStore,
    custom: &[StateEntry],
) -> Result<StateDocument, StateExportError> {
    let identity = schema
        .state_identity()
        .ok_or(StateExportError::MissingStateIdentity)?;
    let mut document = StateDocument::new(
        identity.component().as_str(),
        identity.schema_version().get(),
    )
    .map_err(StateExportError::Document)?;
    for (descriptor, value) in parameters.iter() {
        document
            .insert(StateEntry::parameter(
                descriptor.key().as_str(),
                state_value(value),
            ))
            .map_err(StateExportError::Document)?;
    }
    for entry in custom {
        document
            .insert(entry.clone())
            .map_err(StateExportError::Document)?;
    }
    Ok(document)
}

fn check_identity(document: &StateDocument, expected: &str) -> Result<(), StateValidationError> {
    if document.component_id() != expected {
        return Err(StateValidationError::ComponentIdentityMismatch {
            expected: expected.to_owned(),
            actual: document.component_id().to_owned(),
        });
    }
    Ok(())
}

fn state_value(value: &ParameterValue) -> StateValue {
    match value {
        ParameterValue::Float(value) => StateValue::Float(*value),
        ParameterValue::Integer(value) => StateValue::Signed(*value),
        ParameterValue::Boolean(value) => StateValue::Boolean(*value),
        ParameterValue::Choice(value) => StateValue::Choice(value.as_str().to_owned()),
    }
}

fn parameter_value(value: &StateValue) -> Result<ParameterValue, ParameterValueError> {
    match value {
        StateValue::Float(value) => Ok(ParameterValue::Float(*value)),
        StateValue::Signed(value) => Ok(ParameterValue::Integer(*value)),
        StateValue::Boolean(value) => Ok(ParameterValue::Boolean(*value)),
        StateValue::Choice(value) => ChoiceId::new(value.clone())
            .map(ParameterValue::Choice)
            .map_err(|_| ParameterValueError::UnknownChoice),
        StateValue::Unsigned(_) => Err(ParameterValueError::UnsupportedStateValue("unsigned")),
        StateValue::Text(_) => Err(ParameterValueError::UnsupportedStateValue("text")),
        StateValue::Bytes(_) => Err(ParameterValueError::UnsupportedStateValue("bytes")),
    }
}
