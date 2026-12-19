//! Complete semantic state admission and non-realtime component policy.

use super::{BoundComponent, Component, FrozenControls, InstanceRuntime, Processor};
pub use crate::semantics::{
    ComponentStateError, StateExportError, StateLoadError, StateValidationError,
};
use crate::{
    parameters::{ParameterKind, ParameterStore},
    schema::ComponentSchema,
    semantics::{SemanticState, state_document},
    state::{
        PARAMETER_NAMESPACE, StateDocument, StateEncodeError, StateEntry, StateLimits, encoded_size,
    },
};
use std::sync::Arc;

/// Complete semantic state admitted by one bound definition.
///
/// The schema generation and contents cannot be changed by the recipient.
/// This is a control-thread value, not a serialized document or active DSP.
#[must_use]
pub struct ValidatedState {
    pub(super) parameters: ParameterStore,
    pub(super) custom: ValidatedCustomState,
}

/// Immutable component-owned payload admitted by a particular bound definition.
/// Clone on control threads only. Installing it with prepared resources moves
/// the handle without changing its reference count on the callback.
#[derive(Clone)]
pub struct ValidatedCustomState {
    // The payload can travel independently, so it carries the binding token
    // even when empty. Enclosing states and runtimes borrow this same schema.
    pub(super) schema: Arc<ComponentSchema>,
    entries: Arc<[StateEntry]>,
}

impl ValidatedCustomState {
    /// Complete, canonical payload entries.
    #[must_use]
    pub fn entries(&self) -> &[StateEntry] {
        &self.entries
    }
}

impl ValidatedState {
    /// Immutable schema for these values.
    #[must_use]
    pub fn schema(&self) -> &ComponentSchema {
        &self.custom.schema
    }

    /// Complete, typed base controls in schema order.
    #[must_use]
    pub const fn parameters(&self) -> &ParameterStore {
        &self.parameters
    }

    /// Borrow the admitted component-owned payload independently of scalar controls.
    #[must_use]
    pub const fn custom_state(&self) -> &ValidatedCustomState {
        &self.custom
    }

    /// Require that this custom state stays saveable with every independently valid base value.
    ///
    /// Checks the same wire bounds as the encoder, reserving the longest declared
    /// UTF-8 choice ID for each parameter. No document or payload is copied.
    ///
    /// # Errors
    /// Rejects a missing persistence identity or a schema/custom state footprint
    /// that exceeds the CHSS limits.
    ///
    /// # Panics
    /// Only if an internal schema invariant is broken (an empty choice domain).
    pub fn check_wire_budget(&self, limits: StateLimits) -> Result<(), StateExportError> {
        let identity = self
            .schema()
            .state_identity()
            .ok_or(StateExportError::MissingStateIdentity)?;
        let params = self.schema().parameters();
        let parameters = params.iter().map(|p| {
            let payload_len = match p.kind() {
                ParameterKind::Boolean { .. } => 1,
                ParameterKind::Float { .. } | ParameterKind::Integer { .. } => 8,
                ParameterKind::Choice { options, .. } => options
                    .iter()
                    .map(|option| option.id().as_str().len())
                    .max()
                    .expect("validated choice domain is nonempty"),
            };
            (
                PARAMETER_NAMESPACE.len() + p.key().as_str().len(),
                payload_len,
            )
        });
        let custom = self
            .custom
            .entries()
            .iter()
            .map(|entry| (entry.key().len(), entry.value().payload_len()));
        let count = params
            .len()
            .checked_add(self.custom.entries().len())
            .ok_or(StateExportError::Encode(StateEncodeError::SizeOverflow))?;
        encoded_size(
            identity.component().as_str(),
            count,
            parameters.chain(custom),
            limits,
        )
        .map_err(StateExportError::Encode)?;
        Ok(())
    }

    /// Build a canonical document without running component policy again.
    ///
    /// # Errors
    /// Returns an error if the component has no persistence identity or document construction fails.
    pub fn state_document(&self) -> Result<StateDocument, StateExportError> {
        state_document(
            self.schema().semantics(),
            &self.parameters,
            self.custom.entries(),
        )
    }
}

impl<P: Processor> InstanceRuntime<P> {
    /// Build complete durable state using the component schema's identity.
    ///
    /// # Errors
    ///
    /// Returns [`StateExportError`] for missing identity or document failure.
    pub fn state_document(&self) -> Result<StateDocument, StateExportError> {
        state_document(
            self.schema().semantics(),
            &self.parameters,
            self.custom_state.entries(),
        )
    }

    /// Encode complete durable state under explicit bounds.
    ///
    /// # Errors
    ///
    /// Returns [`StateExportError`] for identity, document, or encoding failure.
    pub fn encode_state(&self, limits: StateLimits) -> Result<Vec<u8>, StateExportError> {
        self.state_document()?
            .encode_with_limits(limits)
            .map_err(StateExportError::Encode)
    }
}

impl<C: Component> BoundComponent<C> {
    /// Admit a complete current-schema document without creating or modifying a runtime.
    ///
    /// # Errors
    /// Rejects the wrong identity, version, invalid/missing values or invalid component state.
    pub fn admit_state(
        &self,
        document: &StateDocument,
    ) -> Result<ValidatedState, StateValidationError> {
        let state = self.schema().semantics().admit_state(document, |custom| {
            self.definition().validate_custom_state(custom)
        })?;
        Ok(ValidatedState::bind(self.shared_schema(), state))
    }

    /// Decode and migrate a bounded document, then admit its complete state without a runtime.
    ///
    /// # Errors
    /// Reports the failed phase. Migrations never see another component's document.
    pub fn decode_state(
        &self,
        bytes: &[u8],
        limits: StateLimits,
    ) -> Result<ValidatedState, StateLoadError> {
        let state = self.schema().semantics().decode_state(
            bytes,
            limits,
            self.definition().state_migrations(),
            |custom| self.definition().validate_custom_state(custom),
        )?;
        Ok(ValidatedState::bind(self.shared_schema(), state))
    }
}

impl<P: Processor> InstanceRuntime<P> {
    /// Replace complete state after framework and component validation.
    ///
    /// Changed custom state freezes active DSP's pre-load controls/resources
    /// until reactivation. Desired state remains independently saveable.
    /// Every accepted replacement, including identical state, revokes outstanding
    /// gesture changes while preserving their matching End authority.
    ///
    /// # Errors
    ///
    /// Returns [`StateValidationError`] without publishing either state domain
    /// or changing restart status if any admission check fails.
    pub fn apply_state<C>(
        &mut self,
        component: &BoundComponent<C>,
        document: &StateDocument,
    ) -> Result<(), StateValidationError>
    where
        C: Component<Processor = P>,
    {
        self.check_component(component)?;
        let candidate = component.admit_state(document)?;
        self.install_state(candidate);
        Ok(())
    }

    fn install_state(&mut self, candidate: ValidatedState) {
        let ValidatedState {
            parameters: candidate_parameters,
            custom: candidate_custom,
        } = candidate;
        if let Some(active) = &mut self.active {
            // Even an identical accepted load invalidates unfinished resource work.
            active.invalidate_preparation();
            if active.frozen_controls.is_none()
                && self.custom_state.entries() != candidate_custom.entries()
            {
                #[cfg(feature = "shared-preparation")]
                active.close_preparation();
                // Snapshot the consumed signal off-thread and move the first
                // pre-load base generation. Later loads cannot retarget old DSP.
                let modulation = self.modulation.clone();
                active.frozen_controls = Some(FrozenControls {
                    parameters: core::mem::replace(&mut self.parameters, candidate_parameters),
                    modulation,
                });
            } else {
                self.parameters = candidate_parameters;
            }
        } else {
            self.parameters = candidate_parameters;
        }
        self.custom_state = candidate_custom;
        if let Some(protocol) = &mut self.gesture_protocol {
            protocol.invalidate_changes();
        }
    }

    /// Decode, migrate, validate, and publish complete semantic state.
    ///
    /// # Errors
    ///
    /// Returns [`StateLoadError`] identifying the failed phase. The runtime is
    /// unchanged on failure; migrations never see another component's state.
    pub fn apply_state_bytes<C>(
        &mut self,
        component: &BoundComponent<C>,
        bytes: &[u8],
        limits: StateLimits,
    ) -> Result<(), StateLoadError>
    where
        C: Component<Processor = P>,
    {
        self.check_component(component)
            .map_err(StateLoadError::Validation)?;
        let candidate = component.decode_state(bytes, limits)?;
        self.install_state(candidate);
        Ok(())
    }

    pub(super) fn check_component<C: Component<Processor = P>>(
        &self,
        component: &BoundComponent<C>,
    ) -> Result<(), StateValidationError> {
        if !component.is_generation(&self.custom_state) {
            return Err(StateValidationError::ComponentBindingMismatch);
        }
        Ok(())
    }
}

impl ValidatedState {
    pub(super) fn defaults(
        component: &impl Component,
        schema: &Arc<ComponentSchema>,
    ) -> Result<Self, StateValidationError> {
        let state = schema
            .semantics()
            .defaults(component.default_custom_state(), |custom| {
                component.validate_custom_state(custom)
            })?;
        Ok(Self::bind(Arc::clone(schema), state))
    }

    fn bind(schema: Arc<ComponentSchema>, state: SemanticState<'_>) -> Self {
        Self {
            parameters: state.parameters,
            custom: ValidatedCustomState {
                schema,
                entries: state.custom.into(),
            },
        }
    }
}
