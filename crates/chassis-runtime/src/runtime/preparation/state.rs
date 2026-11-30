//! Typed prepared state ownership and the explicit admission entry point.

use core::{fmt, mem};

use super::{Component, InstanceRuntime, Processor};
use crate::{
    events::EventSink,
    prepared::{PreparationError, PreparationTicket},
    process::{ProcessBufferSource, ProcessContext},
    runtime::{
        BoundComponent, InstanceProcessError, Process, StateValidationError, ValidatedState,
    },
    state::{StateDocument, StateEntry},
};

/// Processor opt-in for replacing a persisted resource without reactivation.
/// The ordinary activation must build this resource from the admitted custom
/// state. Independent scalar controls must be valid with every admitted object.
pub trait PreparedStateProcessor: Processor {
    /// Immutable resource that represents this processor's persisted custom state.
    type StateResource;

    /// Return the activation-owned resource field used by DSP. The runtime
    /// swaps that field after block admission and before DSP. This accessor
    /// must only borrow the same field: no allocation, destruction, mutation,
    /// blocking, or other work beyond obtaining the reference.
    fn state_resource_mut(&mut self) -> &mut Box<Self::StateResource>;

    /// Capture immutable activation facts for off-thread admission. Certify
    /// that the object represents the given canonical custom entries and that
    /// it preserves topology, latency, and scratch/history compatibility.
    /// Use activation invariants, not facts about the resource currently in use.
    fn state_resource_policy(
        &self,
    ) -> impl Fn(&[StateEntry], &Self::StateResource) -> bool + Send + 'static;
}

/// Failure before starting a prepared state replacement. Existing state and
/// the previous request remain unchanged on error.
#[derive(Debug)]
pub enum StatePreparationError {
    /// The activation cannot issue this request.
    Preparation(PreparationError),
    /// The complete document is invalid for this instance.
    State(StateValidationError),
}

impl fmt::Display for StatePreparationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Preparation(error) => error.fmt(f),
            Self::State(error) => error.fmt(f),
        }
    }
}

impl core::error::Error for StatePreparationError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Preparation(error) => Some(error),
            Self::State(error) => Some(error),
        }
    }
}

type Compatibility<R> = dyn Fn(&[StateEntry], &R) -> bool + Send;

/// Owned, validated preparation input; does not borrow the runtime. A worker
/// may build the resource from its custom entries, then check and pair it here.
#[must_use]
pub struct StatePreparation<R> {
    ticket: PreparationTicket,
    candidate: ValidatedState,
    compatible: Box<Compatibility<R>>,
}

impl<R> StatePreparation<R> {
    /// The validated custom entries the prepared resource must represent.
    #[must_use]
    pub fn custom_state(&self) -> &[StateEntry] {
        self.candidate.custom_state().entries()
    }

    /// Pair the candidate with a compatible resource, off the callback. This
    /// does not adopt anything or check that this request is still current.
    ///
    /// # Errors
    /// Returns the object if it does not match the candidate or the activation
    /// cannot use it. This consumes the preparation request in either case.
    pub fn complete(self, resource: Box<R>) -> Result<PreparedState<R>, Box<R>> {
        if !(self.compatible)(self.candidate.custom_state().entries(), &resource) {
            return Err(resource);
        }
        Ok(PreparedState {
            ticket: Some(self.ticket),
            candidate: self.candidate,
            resource,
        })
    }
}

/// A prepared complete state and its matching object. A successful adoption
/// replaces this packet's contents with the old state and retired object. The
/// caller owns it throughout; keep it alive until it can be reclaimed off RT.
#[must_use]
pub struct PreparedState<R> {
    ticket: Option<PreparationTicket>,
    candidate: ValidatedState,
    resource: Box<R>,
}

impl<R> PreparedState<R> {
    /// Whether the transaction committed, even if DSP subsequently failed.
    #[must_use]
    pub const fn is_adopted(&self) -> bool {
        self.ticket.is_none()
    }

    /// Reclaim the object for disposal or reuse, off the callback. This is the
    /// retired object after adoption, or the unused replacement otherwise.
    #[must_use]
    pub fn into_resource(self) -> Box<R> {
        self.resource
    }
}

impl<P: PreparedStateProcessor> InstanceRuntime<P> {
    /// Validate complete current-schema state and issue a resource request off
    /// the callback. The request is not accepted state; saves and ordinary DSP
    /// still see the old generation. Issuing a request supersedes previous
    /// preparation even if this worker later fails. This path uses exclusive
    /// runtime access, not the shared transient publisher.
    ///
    /// # Errors
    /// The activation must be usable, not frozen, and not using a shared
    /// publisher. The complete document must pass ordinary state validation.
    pub fn begin_state_preparation<C: Component<Processor = P>>(
        &mut self,
        component: &BoundComponent<C>,
        document: &StateDocument,
    ) -> Result<StatePreparation<P::StateResource>, StatePreparationError> {
        self.check_component(component)
            .map_err(StatePreparationError::State)?;
        let active = self
            .active
            .as_mut()
            .ok_or(StatePreparationError::Preparation(
                PreparationError::Inactive,
            ))?;
        active
            .check_preparation_mode()
            .map_err(StatePreparationError::Preparation)?;
        let candidate = component
            .admit_state(document)
            .map_err(StatePreparationError::State)?;
        let compatible = Box::new(active.processor.state_resource_policy());
        let ticket = PreparationTicket::issue().map_err(StatePreparationError::Preparation)?;
        active.preparation = Some(ticket.id());
        Ok(StatePreparation {
            ticket,
            candidate,
            compatible,
        })
    }

    /// Process a block that may adopt a validated complete state and prepared
    /// resource. Check endpoint/event admission against that state's controls,
    /// then install both before DSP. External held modulation is preserved;
    /// open gestures lose Change authority but can still End. The packet
    /// retains all displaced ownership, to be reclaimed off the callback.
    ///
    /// # Errors
    /// Returns [`InstanceProcessError::StalePreparedState`] for an already
    /// adopted, revoked, superseded, or foreign packet. Other admission errors
    /// leave the packet pending. A product error after adoption ends the
    /// activation without rolling back the load or retaining timed endpoints
    /// or a new tail snapshot.
    ///
    /// # Panics
    /// As for ordinary processing, a product panic requires abandoning the
    /// run. An already committed replacement remains the saveable generation.
    pub fn process_source_with_prepared_state<'source, S>(
        &mut self,
        frame_count: u32,
        context: ProcessContext<'_>,
        source: &'source mut dyn ProcessBufferSource<S>,
        sink: Option<&'source mut dyn EventSink>,
        change: &mut PreparedState<P::StateResource>,
    ) -> Result<(), InstanceProcessError>
    where
        P: Process<S>,
    {
        let active = self
            .active
            .as_ref()
            .ok_or(InstanceProcessError::NotActive)?;
        active.check_process()?;
        if change
            .ticket
            .as_ref()
            .is_none_or(|ticket| active.preparation != Some(ticket.id()))
        {
            return Err(InstanceProcessError::StalePreparedState);
        }
        let PreparedState {
            ticket,
            candidate,
            resource,
        } = change;
        self.process_source_impl(
            frame_count,
            context,
            source,
            sink,
            Some((candidate, |processor: &mut P| {
                mem::swap(resource, processor.state_resource_mut());
                *ticket = None;
            })),
        )
    }
}
