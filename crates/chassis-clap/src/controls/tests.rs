use std::{
    sync::{Arc, atomic::Ordering, mpsc::sync_channel},
    time::{Duration, Instant},
};

use super::*;

#[test]
fn registered_loader_inherits_claim_before_new_delivery_or_scalar_edit() {
    let outbox = Arc::new(ControlOutbox::new(3, 3).unwrap());
    let (acquired, ready) = sync_channel(1);
    let (release, resume) = sync_channel::<()>(1);
    std::thread::scope(|scope| {
        let delivery = outbox.try_claim().unwrap();
        let offer = delivery.mark_offer(current_thread());
        let waiting = Arc::clone(&outbox);
        let loader = scope.spawn(move || {
            let claim = waiting.claim_mutation().unwrap();
            acquired.send(()).unwrap();
            let _ = resume.recv_timeout(Duration::from_secs(5));
            drop(claim);
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        while outbox.claim_state.load(Ordering::Acquire) & MUTATION_WAITING == 0
            && Instant::now() < deadline
        {
            std::thread::yield_now();
        }
        let registered = outbox.claim_state.load(Ordering::Acquire) & MUTATION_WAITING != 0;
        let denied_while_waiting = outbox.try_claim().is_none();
        // Release the initial claim before asserting so a regression cannot
        // leave the loader waiting when the thread scope tries to join.
        drop(offer);
        drop(delivery);
        let acquired = ready.recv_timeout(Duration::from_secs(5));
        let handed_off = outbox.claim_state.load(Ordering::Acquire) == CLAIMED;
        let denied_after_handoff = outbox.try_claim().is_none();
        drop(release);
        loader.join().unwrap();
        assert!(registered && denied_while_waiting);
        acquired.unwrap();
        assert!(handed_off && denied_after_handoff);
    });
    assert_eq!(outbox.claim_state.load(Ordering::Acquire), 0);
    assert!(outbox.try_claim().is_some());
}

#[test]
fn nested_output_offers_reject_a_load_of_either_suspended_instance() {
    let a = ControlOutbox::new(3, 3).unwrap();
    let b = ControlOutbox::new(3, 3).unwrap();
    let thread = current_thread();
    let a_claim = a.try_claim().unwrap();
    let a_output = a_claim.mark_offer(thread);
    assert!(
        b.claim_mutation().is_some(),
        "an unrelated instance is not reentered"
    );
    {
        let b_claim = b.try_claim().unwrap();
        let _b_output = b_claim.mark_offer(thread);
        // A -> B -> A must not lose the suspended A claim beneath B's offer.
        assert!(a.reentered_offer());
        assert!(b.reentered_offer());
        assert!(a.claim_mutation().is_none());
        assert!(b.claim_mutation().is_none());
    }
    assert!(a.reentered_offer());
    assert!(!b.reentered_offer());
    assert!(a.claim_mutation().is_none());
    drop(a_output);
    drop(a_claim);
    assert!(a.claim_mutation().is_some());
    assert!(b.claim_mutation().is_some());
}

#[test]
fn failure_closes_live_end_debt_after_all_queued_records_were_delivered() {
    let descriptors =
        [
            chassis_runtime::parameters::ParameterDescriptor::float("gain", "Gain", 0.0, 1.0, 0.5)
                .unwrap(),
        ];
    let parameters = ClapStateProjection::for_test(&descriptors, &[("gain", 1)]).unwrap();
    let outbox = ControlOutbox::new(3, 3).unwrap();
    let mut state = ControllerState {
        controller: (),
        protocol: GestureProtocol::new(1),
        reserved_ends: 0,
        disabled: false,
    };
    let mut callback = false;
    let token = {
        let mut controls = ClapControls {
            parameters: &parameters,
            outbox: &outbox,
            protocol: &mut state.protocol,
            reserved_ends: &mut state.reserved_ends,
            callback_requested: &mut callback,
            host_available: true,
            _main_thread: PhantomData,
        };
        controls.begin(ParameterIndex::new(0)).unwrap()
    };
    assert!(matches!(
        outbox.queue.peek(),
        Some(ControlNotice::Begin { .. })
    ));
    outbox.queue.pop();
    assert!(!outbox.has_pending());
    state.fail(&outbox);
    assert!(state.disabled);
    assert_eq!(state.reserved_ends, 0);
    assert_eq!(
        state.protocol.end(&token),
        Err(ControlError::InvalidGesture)
    );
    assert_eq!(
        outbox.queue.peek(),
        Some(ControlNotice::End {
            parameter: ParameterIndex::new(0)
        })
    );
    state.fail(&outbox);
    outbox.queue.pop();
    assert!(!outbox.has_pending());
}
