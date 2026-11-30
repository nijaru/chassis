//! Activation setup and exclusive access for optional prepared resources.

mod state;

pub use state::{PreparedState, PreparedStateProcessor, StatePreparation, StatePreparationError};

use super::{ActiveRuntime, Component, InstanceRuntime, Processor};
use crate::prepared::{
    PreparationError, PreparationTicket, PreparedProcessor, RejectedPreparation,
};
#[cfg(feature = "shared-preparation")]
use crate::prepared::{PreparedPublisher, shared::AudioPreparation};

impl<P> ActiveRuntime<P> {
    fn check_preparation_mode(&self) -> Result<(), PreparationError> {
        if self.failed {
            return Err(PreparationError::ActivationFailed);
        }
        if self.frozen_controls.is_some() {
            return Err(PreparationError::ReactivationPending);
        }
        #[cfg(feature = "shared-preparation")]
        if self.shared_preparation.is_some() {
            return Err(PreparationError::SharedAttached);
        }
        Ok(())
    }
}

impl<P: PreparedProcessor> InstanceRuntime<P> {
    /// Attach a shared control-side publisher before handing this active
    /// runtime to audio. Allocates the two transfer slots and captures the
    /// product's immutable compatibility policy off callback. Local staging
    /// is no longer available for this activation.
    ///
    /// # Errors
    /// The runtime must have a usable activation, not waiting for reactivation
    /// and not already attached. Cancel and collect any locally staged or retired
    /// objects before attaching. A successful attach invalidates local tickets.
    #[cfg(feature = "shared-preparation")]
    pub fn attach_prepared_publisher(
        &mut self,
    ) -> Result<PreparedPublisher<P::Resource>, PreparationError>
    where
        P::Resource: Send,
    {
        let active = self.active.as_mut().ok_or(PreparationError::Inactive)?;
        active.check_preparation_mode()?;
        let compatible = active.processor.preparation_policy();
        let slot = active.processor.prepared_slot();
        if slot.has_local_objects() {
            return Err(PreparationError::Busy);
        }
        let (audio, publisher, gate) = AudioPreparation::connect(compatible);
        slot.delivery = Some(audio);
        active.preparation = None;
        active.shared_preparation = Some(gate);
        Ok(publisher)
    }

    /// Issue a new resource request, superseding any pending request or result.
    /// Call off the callback under exclusive runtime access. The caller owns
    /// preparation inputs, scheduling and any worker lifetime.
    ///
    /// # Errors
    /// Inactive runtimes, failed activations, and runtimes keeping old custom
    /// resources until reactivation cannot accept requests. Ticket identity cannot wrap.
    pub fn begin_preparation(&mut self) -> Result<PreparationTicket, PreparationError> {
        let active = self.active.as_mut().ok_or(PreparationError::Inactive)?;
        active.check_preparation_mode()?;
        let ticket = PreparationTicket::issue()?;
        active.preparation = Some(ticket.id());
        Ok(ticket)
    }

    /// Check and stage a completion on the control side, under exclusive
    /// runtime access. A displaced pending result returns to this caller.
    /// The active object changes only when DSP adopts it in an admitted block.
    ///
    /// # Errors
    /// Returns ownership if the activation cannot accept preparation or the
    /// completion is stale or incompatible.
    pub fn stage_prepared(
        &mut self,
        ticket: PreparationTicket,
        resource: Box<P::Resource>,
    ) -> Result<Option<Box<P::Resource>>, RejectedPreparation<P::Resource>> {
        let id = ticket.id();
        let reason = match self.active.as_mut() {
            None => PreparationError::Inactive,
            Some(active) => match active.check_preparation_mode() {
                Err(reason) => reason,
                Ok(()) if active.preparation != Some(id) => PreparationError::Stale,
                Ok(()) if !active.processor.preparation_policy()(&resource) => {
                    PreparationError::Incompatible
                }
                Ok(()) => return Ok(active.processor.prepared_slot().stage(id, resource)),
            },
        };
        Err(RejectedPreparation {
            reason,
            ticket,
            resource,
        })
    }

    /// Take one retired or superseded object on the control side for reuse or
    /// destruction. A current, not-yet-adopted result is not removed. Call again
    /// to drain a stale result if both slots were occupied. A failed activation
    /// retains all remaining processor-owned objects until deactivation.
    pub fn take_unused_prepared(&mut self) -> Option<Box<P::Resource>> {
        let active = self.active.as_mut()?;
        if active.failed {
            return None;
        }
        active
            .processor
            .prepared_slot()
            .take_unused(active.preparation)
    }
}

impl<P: Processor> InstanceRuntime<P> {
    /// Invalidate the current request and any unadopted prepared resource or
    /// state. This neither interrupts a worker nor changes the active resource.
    pub fn cancel_preparation(&mut self) {
        if let Some(active) = &mut self.active {
            active.invalidate_preparation();
        }
    }
}
