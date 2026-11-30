//! Non-realtime complete-state projection. No callback enters this module.

use std::fmt;

use chassis_runtime::{
    runtime::{StateExportError, ValidatedCustomState, ValidatedState},
    schema::StateIdentity,
    state::{StateDocument, StateDocumentError, StateEncodeError, StateEntry, StateLimits},
};

use super::{ClapStateProjection, publication::PublicationError};

pub(crate) struct PreparedState {
    values: Vec<f64>,
    custom: ValidatedCustomState,
}

impl ClapStateProjection {
    /// Capture the payload and the generation that must accompany it.
    /// A callback never changes the custom epoch. Before starting DSP the
    /// adapter checks this epoch against the synchronized controls.
    pub(crate) fn activation_custom(
        &self,
    ) -> Result<(ValidatedCustomState, u64), StateProjectionError> {
        let custom = self
            .custom
            .lock()
            .map_err(|_| StateProjectionError::Poisoned)?;
        let payload = custom
            .as_ref()
            .ok_or(StateProjectionError::MissingDefaults)?;
        Ok((payload.clone(), self.publication.custom_generation()))
    }

    /// Hold custom ownership stable while reading one completed scalar/epoch
    /// transaction. The lock is released before encoding, stream I/O or host calls.
    pub(crate) fn state_document(
        &self,
        identity: &StateIdentity,
    ) -> Result<(StateDocument, u64), StateProjectionError> {
        let custom = self
            .custom
            .lock()
            .map_err(|_| StateProjectionError::Poisoned)?;
        let mut values = vec![0.0; self.publication.len()];
        let snapshot = self
            .publication
            .snapshot_control_into(&mut values)
            .map_err(StateProjectionError::Publication)?;
        let mut document = StateDocument::new(
            identity.component().as_str(),
            identity.schema_version().get(),
        )
        .map_err(StateProjectionError::Document)?;
        for (binding, value) in self.bindings.iter().zip(values) {
            let state_value = binding
                .state_value(value)
                .ok_or(StateProjectionError::InvalidValue)?;
            document
                .insert(StateEntry::parameter(
                    binding.descriptor.key().as_str(),
                    state_value,
                ))
                .map_err(StateProjectionError::Document)?;
        }
        for entry in custom
            .as_ref()
            .into_iter()
            .flat_map(ValidatedCustomState::entries)
        {
            document
                .insert(entry.clone())
                .map_err(StateProjectionError::Document)?;
        }
        Ok((document, snapshot.custom_generation))
    }

    pub(crate) fn encode_state(
        &self,
        identity: &StateIdentity,
        limits: StateLimits,
    ) -> Result<Vec<u8>, StateProjectionError> {
        self.state_document(identity)?
            .0
            .encode_with_limits(limits)
            .map_err(StateProjectionError::Encode)
    }

    /// Project admitted semantic state into the native publication domain.
    /// Only the owning component binding supplies this value. The adapter is
    /// responsible for the deployment budget and native scalar representation.
    pub(crate) fn prepare_state(
        &self,
        state: &ValidatedState,
    ) -> Result<PreparedState, StateProjectionError> {
        state
            .check_wire_budget(StateLimits::default())
            .map_err(StateProjectionError::Budget)?;
        let descriptors = state.schema().parameters();
        if descriptors.len() != self.bindings.len()
            || !self
                .bindings
                .iter()
                .zip(descriptors)
                .all(|(binding, descriptor)| &binding.descriptor == descriptor)
        {
            return Err(StateProjectionError::BindingMismatch);
        }
        let values = self
            .bindings
            .iter()
            .map(|binding| {
                let value = state
                    .parameters()
                    .get_event_value(binding.index())
                    .ok_or(StateProjectionError::InvalidValue)?;
                binding
                    .plain_value(value)
                    .ok_or(StateProjectionError::InvalidValue)
            })
            .collect::<Result<_, _>>()?;
        Ok(PreparedState {
            values,
            custom: state.custom_state().clone(),
        })
    }

    /// Commit a fully admitted candidate. Return the scalar scratch and retired
    /// custom payload for reclamation after releasing the delivery claim.
    pub(crate) fn publish_state(
        &self,
        state: PreparedState,
    ) -> Result<(Vec<f64>, Option<ValidatedCustomState>), StateProjectionError> {
        let mut custom = self
            .custom
            .lock()
            .map_err(|_| StateProjectionError::Poisoned)?;
        let previous = custom
            .as_ref()
            .map_or(&[][..], ValidatedCustomState::entries);
        let changed = previous != state.custom.entries();
        // Exhaustion leaves all fields unchanged. While the mutex is held, no
        // save/activation can observe the interval between the atomic transaction
        // and this infallible ownership swap; RT sees only the fixed-width epoch.
        self.publication
            .publish_values_control(&state.values, changed)
            .map_err(StateProjectionError::Publication)?;
        Ok((state.values, custom.replace(state.custom)))
    }
}

#[cfg(test)]
impl ClapStateProjection {
    pub(super) fn load_test_state(
        &self,
        document: &StateDocument,
        identity: &StateIdentity,
    ) -> Result<(), Box<dyn std::error::Error>> {
        use chassis_runtime::{
            parameters::{ParameterDescriptor, ParameterStore},
            process::ActivationConfig,
            runtime::{BoundComponent, Component, ComponentStateError, Processor},
            schema::{ComponentSchema, ComponentSchemaError},
        };
        struct TestComponent(Vec<ParameterDescriptor>, StateIdentity);
        struct NoDsp;
        impl Processor for NoDsp {}
        impl Component for TestComponent {
            type Processor = NoDsp;
            type ActivationError = std::convert::Infallible;
            fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
                ComponentSchema::stereo_effect_with_state(
                    self.1.component().clone(),
                    self.1.schema_version(),
                    self.0.clone(),
                )
            }
            fn validate_custom_state(&self, _: &[StateEntry]) -> Result<(), ComponentStateError> {
                Ok(())
            }
            fn activate(
                &self,
                _: &ActivationConfig<'_>,
                _: &ParameterStore,
                _: &[StateEntry],
            ) -> Result<NoDsp, Self::ActivationError> {
                Ok(NoDsp)
            }
        }
        let definition = BoundComponent::new(TestComponent(
            self.bindings.iter().map(|b| b.descriptor.clone()).collect(),
            identity.clone(),
        ))?;
        let state = definition.admit_state(document)?;
        self.publish_state(self.prepare_state(&state)?)?;
        Ok(())
    }
}

#[derive(Debug)]
pub(crate) enum StateProjectionError {
    Document(StateDocumentError),
    Encode(StateEncodeError),
    Publication(PublicationError),
    Poisoned,
    MissingDefaults,
    Budget(StateExportError),
    BindingMismatch,
    InvalidValue,
}

impl fmt::Display for StateProjectionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Document(error) => write!(formatter, "state document is invalid: {error}"),
            Self::Encode(error) => write!(formatter, "state could not be encoded: {error}"),
            Self::Publication(error) => error.fmt(formatter),
            Self::Poisoned => formatter.write_str("custom-state ownership is poisoned"),
            Self::MissingDefaults => formatter.write_str("CLAP state has not been initialized"),
            Self::Budget(error) => error.fmt(formatter),
            Self::BindingMismatch => {
                formatter.write_str("state does not match the CLAP parameter binding")
            }
            Self::InvalidValue => formatter.write_str("state contains an invalid value"),
        }
    }
}
impl std::error::Error for StateProjectionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Document(error) => Some(error),
            Self::Encode(error) => Some(error),
            Self::Budget(error) => Some(error),
            Self::Publication(error) => Some(error),
            _ => None,
        }
    }
}
