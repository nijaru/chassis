use core::{
    mem,
    sync::atomic::{AtomicU64, Ordering},
};
use std::sync::Arc;

use rtrb::{Consumer, Producer, RingBuffer};

use super::{MAX_REQUEST, PreparationError, PreparationTicket, RejectedPreparation};

const CLOSED: u64 = MAX_REQUEST + 1;

#[derive(Default)]
pub(crate) struct PreparationGate(AtomicU64);

impl PreparationGate {
    pub(crate) fn invalidate(&self) {
        self.0.fetch_and(CLOSED, Ordering::AcqRel);
    }

    pub(crate) fn close(&self) {
        self.0.fetch_or(CLOSED, Ordering::AcqRel);
    }

    fn check(&self, ticket: PreparationTicket) -> Result<(), PreparationError> {
        let state = self.0.load(Ordering::Acquire);
        if state & CLOSED != 0 {
            Err(PreparationError::Closed)
        } else if state != ticket.id().get() {
            Err(PreparationError::Stale)
        } else {
            Ok(())
        }
    }

    fn claim(&self, ticket: PreparationTicket) -> bool {
        // Cancellation, supersession, reset and closure compete with this one
        // claim. Once it wins, none can revoke the resource used for this block.
        self.0
            .compare_exchange(ticket.id().get(), 0, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
}

struct Completion<R> {
    ticket: PreparationTicket,
    resource: Box<R>,
}

/// Ownership returned by the audio side after handling a submitted result.
#[derive(Debug)]
pub enum PreparedReturn<R> {
    /// The replacement became active; this is the displaced resource.
    Retired(Box<R>),
    /// The request was invalidated before adoption; this is the submitted resource.
    Unadopted(Box<R>),
}

/// Single control-side publisher for a transient resource slot. All methods
/// and destruction belong off the callback. Give workers input and a ticket,
/// not this endpoint. Keep at most one object submitted until its return is read.
///
/// Dropping this endpoint closes publication. For shutdown, end submissions and
/// process/reset access, drop both the publisher and the activation off audio,
/// and join or fence workers before unloading the code they or their results use.
/// Unread or unprocessed objects are destroyed by the last endpoint owner, not
/// by a future callback. A successful submission does not guarantee a receipt
/// after the runtime has stopped processing.
pub struct PreparedPublisher<R> {
    submission: Producer<Completion<R>>,
    returns: Consumer<PreparedReturn<R>>,
    gate: Arc<PreparationGate>,
    compatible: Box<dyn Fn(&R) -> bool + Send>,
    outstanding: bool,
}

impl<R> PreparedPublisher<R> {
    /// Issue a request before starting work. Supersedes an earlier unclaimed
    /// request but does not recover its outstanding submission credit.
    ///
    /// # Errors
    /// Publication is closed or ticket identities are exhausted.
    pub fn begin_preparation(&mut self) -> Result<PreparationTicket, PreparationError> {
        if self.gate.0.load(Ordering::Acquire) & CLOSED != 0 {
            return Err(PreparationError::Closed);
        }
        let ticket = PreparationTicket::issue()?;
        self.gate
            .0
            .try_update(Ordering::AcqRel, Ordering::Acquire, |state| {
                (state & CLOSED == 0).then_some(ticket.id().get())
            })
            .map_err(|_| PreparationError::Closed)?;
        Ok(ticket)
    }

    /// Cancel the current unclaimed request without reclaiming any object or
    /// waiting on the worker. Late results still belong to whoever owns them.
    pub fn cancel_preparation(&mut self) {
        self.gate.invalidate();
    }

    /// Validate a completed object off audio and try to enqueue it. Success
    /// only means it was queued. Invalidation can still race enqueue, and a
    /// stopped runtime need not return a receipt. An admitted block must still
    /// claim the request.
    ///
    /// # Errors
    /// Returns the ticket and object if the activation is closed, the request
    /// is stale, the previous submission has not been collected, or the object
    /// is incompatible. After `Busy`, the still-current ticket can be retried.
    #[expect(
        clippy::missing_panics_doc,
        reason = "submission capacity is guaranteed by the single outstanding credit"
    )]
    pub fn try_stage(
        &mut self,
        ticket: PreparationTicket,
        resource: Box<R>,
    ) -> Result<(), RejectedPreparation<R>> {
        let admission = self.gate.check(ticket).and_then(|()| {
            if self.outstanding {
                return Err(PreparationError::Busy);
            }
            if !(self.compatible)(&resource) {
                return Err(PreparationError::Incompatible);
            }
            // Validation can outlast the activation or the current request.
            self.gate.check(ticket)
        });
        if let Err(reason) = admission {
            return Err(RejectedPreparation {
                reason,
                ticket,
                resource,
            });
        }
        self.submission
            .push(Completion { ticket, resource })
            .expect("no submission without taking the previous return");
        self.outstanding = true;
        Ok(())
    }

    /// Collect at most one returned resource. Only consuming the return restores
    /// submission credit. The caller may recycle or destroy this object off RT.
    pub fn take_return(&mut self) -> Option<PreparedReturn<R>> {
        let receipt = self.returns.pop().ok()?;
        self.outstanding = false;
        Some(receipt)
    }
}

impl<R> Drop for PreparedPublisher<R> {
    fn drop(&mut self) {
        self.gate.close();
    }
}

pub(crate) struct AudioPreparation<R> {
    submission: Consumer<Completion<R>>,
    returns: Producer<PreparedReturn<R>>,
    unreturned: Option<PreparedReturn<R>>,
    gate: Arc<PreparationGate>,
}

impl<R> AudioPreparation<R> {
    pub(crate) fn connect(
        compatible: impl Fn(&R) -> bool + Send + 'static,
    ) -> (Self, PreparedPublisher<R>, Arc<PreparationGate>) {
        let gate = Arc::new(PreparationGate::default());
        let (submission, receive) = RingBuffer::new(1);
        let (send_back, returns) = RingBuffer::new(1);
        let audio = Self {
            submission: receive,
            returns: send_back,
            unreturned: None,
            gate: Arc::clone(&gate),
        };
        let publisher = PreparedPublisher {
            submission,
            returns,
            gate: Arc::clone(&gate),
            compatible: Box::new(compatible),
            outstanding: false,
        };
        (audio, publisher, gate)
    }

    pub(crate) fn adopt(&mut self, active: &mut Box<R>) {
        let Ok(Completion { ticket, resource }) = self.submission.pop() else {
            return;
        };
        let receipt = if self.gate.claim(ticket) {
            PreparedReturn::Retired(mem::replace(active, resource))
        } else {
            PreparedReturn::Unadopted(resource)
        };
        // Publication spends the only credit across both queues. Seeing the next
        // submission also happens after the consumer freed the last return slot.
        if let Err(rtrb::PushError::Full(receipt)) = self.returns.push(receipt) {
            // The control endpoint closed with one submission still in flight.
            // Retain ownership until the audio owner is torn down off callback.
            debug_assert!(self.unreturned.is_none());
            self.unreturned = Some(receipt);
        }
    }
}

impl<R> Drop for AudioPreparation<R> {
    fn drop(&mut self) {
        self.gate.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc::sync_channel, thread, time::Duration};

    #[test]
    fn shutdown_during_compatibility_check_returns_submission_ownership() {
        let timeout = Duration::from_secs(5);
        let (started, checking) = sync_channel(0);
        let (finish, resume) = sync_channel(0);
        let (audio, mut publisher, _) = AudioPreparation::connect(move |_: &u32| {
            started.send(()).unwrap();
            resume.recv_timeout(timeout).unwrap();
            true
        });
        let ticket = publisher.begin_preparation().unwrap();
        thread::scope(|scope| {
            let stage = scope.spawn(move || publisher.try_stage(ticket, Box::new(73)));
            checking.recv_timeout(timeout).unwrap();
            drop(audio);
            finish.send(()).unwrap();
            let rejected = stage.join().unwrap().unwrap_err();
            assert_eq!(rejected.reason, PreparationError::Closed);
            assert_eq!(*rejected.resource, 73);
        });
    }

    #[test]
    fn full_return_slot_retains_the_displaced_resource() {
        let (mut audio, mut publisher, _) = AudioPreparation::connect(|_: &u32| true);
        audio
            .returns
            .push(PreparedReturn::Retired(Box::new(99)))
            .unwrap();
        let ticket = publisher.begin_preparation().unwrap();
        publisher.try_stage(ticket, Box::new(1)).unwrap();
        let mut active = Box::new(0);
        audio.adopt(&mut active);
        assert_eq!(*active, 1);
        let Some(PreparedReturn::Retired(retained)) = &audio.unreturned else {
            panic!("displaced resource must remain owned off audio");
        };
        assert_eq!(**retained, 0);
    }
}
