//! Non-realtime complete-state projection. No callback enters this module.

use std::fmt;

use chassis_runtime::{
    runtime::{StateExportError, ValidatedCustomState, ValidatedState},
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
        Ok((custom.clone(), self.publication.custom_generation()))
    }

    /// Hold custom ownership stable while reading one completed scalar/epoch
    /// transaction. The lock is released before encoding, stream I/O or host calls.
    pub(crate) fn state_document(&self) -> Result<(StateDocument, u64), StateProjectionError> {
        let mut values = vec![0.0; self.publication.len()];
        let (snapshot, custom) = {
            let custom = self
                .custom
                .lock()
                .map_err(|_| StateProjectionError::Poisoned)?;
            let snapshot = self
                .publication
                .snapshot_control_into(&mut values)
                .map_err(StateProjectionError::Publication)?;
            (snapshot, custom.clone())
        };
        let identity = self
            .schema
            .state_identity()
            .expect("CLAP admission requires state identity");
        let mut document = StateDocument::new(
            identity.component().as_str(),
            identity.schema_version().get(),
        )
        .map_err(StateProjectionError::Document)?;
        for (binding, value) in self.bindings().zip(values) {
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
        for entry in custom.entries() {
            document
                .insert(entry.clone())
                .map_err(StateProjectionError::Document)?;
        }
        Ok((document, snapshot.custom_generation))
    }

    pub(crate) fn encode_state(
        &self,
        limits: StateLimits,
    ) -> Result<Vec<u8>, StateProjectionError> {
        self.state_document()?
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
        if !std::ptr::eq(self.schema.as_ref(), state.schema()) {
            return Err(StateProjectionError::BindingMismatch);
        }
        let values = self
            .bindings()
            .map(|binding| {
                binding
                    .store_plain(state.parameters())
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
    ) -> Result<(Vec<f64>, ValidatedCustomState), StateProjectionError> {
        let mut custom = self
            .custom
            .lock()
            .map_err(|_| StateProjectionError::Poisoned)?;
        let changed = custom.entries() != state.custom.entries();
        // Exhaustion leaves all fields unchanged. While the mutex is held, no
        // save/activation can observe the interval between the atomic transaction
        // and this infallible ownership swap; RT sees only the fixed-width epoch.
        self.publication
            .publish_values_control(&state.values, changed)
            .map_err(StateProjectionError::Publication)?;
        Ok((state.values, std::mem::replace(&mut *custom, state.custom)))
    }
}

#[cfg(test)]
mod fixtures {
    use super::*;
    use crate::parameters::ParameterMappingError;
    use chassis_runtime::{
        parameters::{ParameterDescriptor, ParameterStore},
        process::ActivationConfig,
        runtime::{BoundComponent, Component, ComponentStateError, Processor},
        schema::{ComponentId, ComponentSchema, ComponentSchemaError, StateSchemaVersion},
    };
    pub(crate) struct TestComponent(Vec<ParameterDescriptor>);
    pub(crate) struct NoDsp;
    impl Processor for NoDsp {}
    impl Component for TestComponent {
        type Processor = NoDsp;
        type ActivationError = std::convert::Infallible;
        fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
            ComponentSchema::stereo_effect_with_state(
                ComponentId::new("com.example.test").unwrap(),
                StateSchemaVersion::new(1),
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

    impl ClapStateProjection {
        pub(crate) fn for_test(
            descriptors: &[ParameterDescriptor],
            mappings: &[(&str, u32)],
        ) -> Result<Self, ParameterMappingError> {
            Self::test_fixture(descriptors, mappings).map(|(state, _)| state)
        }

        pub(in crate::parameters) fn test_fixture(
            descriptors: &[ParameterDescriptor],
            mappings: &[(&str, u32)],
        ) -> Result<(Self, BoundComponent<TestComponent>), ParameterMappingError> {
            let component = BoundComponent::new(TestComponent(descriptors.to_vec())).unwrap();
            Ok((Self::new(&component, mappings)?, component))
        }

        pub(in crate::parameters) fn load_test_state(
            &self,
            document: &StateDocument,
            component: &BoundComponent<TestComponent>,
        ) -> Result<(), Box<dyn std::error::Error>> {
            let state = component.admit_state(document)?;
            self.publish_state(self.prepare_state(&state)?)?;
            Ok(())
        }
    }
}

#[derive(Debug)]
pub(crate) enum StateProjectionError {
    Document(StateDocumentError),
    Encode(StateEncodeError),
    Publication(PublicationError),
    Poisoned,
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
