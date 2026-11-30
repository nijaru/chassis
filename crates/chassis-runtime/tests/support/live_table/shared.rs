use super::*;
use chassis_runtime::prepared::PreparedReturn;
use std::{thread, time::Instant};

#[test]
fn failed_run_closes_shared_publication_without_reclaiming_resources() {
    let component = BoundComponent::new(Definition {
        fail: true,
        ..Definition::default()
    })
    .unwrap();
    let mut runtime = runtime(&component);
    let mut publisher = runtime.attach_prepared_publisher().unwrap();
    let ticket = publisher.begin_preparation().unwrap();
    publisher
        .try_stage(ticket, component.definition().prepare(&[3.0, 7.0]))
        .unwrap();
    // render checks callback allocation and reclamation on both paths.
    assert!(matches!(
        render(&mut runtime, ProcessMode::Realtime, &[]).0,
        Err(InstanceProcessError::Processor(_))
    ));
    assert_eq!(
        render(&mut runtime, ProcessMode::Realtime, &[]).0,
        Err(InstanceProcessError::ActivationFailed)
    );
    assert!(matches!(
        publisher.begin_preparation(),
        Err(PreparationError::Closed)
    ));
    let retired = publisher
        .take_return()
        .expect("return survives DSP failure");
    assert!(matches!(&retired, PreparedReturn::Retired(_)));
    assert_eq!(component.definition().drops.load(Ordering::Relaxed), 0);
    drop(retired);
    runtime.deactivate().unwrap();
    assert_eq!(component.definition().drops.load(Ordering::Relaxed), 2);
}

#[test]
#[allow(clippy::float_cmp, reason = "table entries are exact copied values")]
fn control_hands_objects_to_an_audio_owned_runtime_and_gets_one_return_per_submission() {
    let definition = BoundComponent::new(Definition::default()).unwrap();
    let mut runtime = runtime(&definition);
    let mut publisher = runtime.attach_prepared_publisher().unwrap();
    let first = publisher.begin_preparation().unwrap();
    let (advance, wait) = sync_channel::<()>(0);
    let (report, result) = sync_channel(1);

    std::thread::scope(|scope| {
        let retained = definition.definition();
        let prepared = scope.spawn(move || (first, retained.prepare(&[3.0, 7.0])));
        let audio = scope.spawn(move || {
            let mut runtime = runtime;
            wait.recv_timeout(Duration::from_secs(5)).unwrap();
            let heap = HeapProbe::start();
            let invalid = runtime.process::<f64>(2, context(ProcessMode::Realtime, &[]), &mut []);
            heap.assert_empty();
            assert!(matches!(
                invalid,
                Err(InstanceProcessError::InvalidAudioEndpoint(_))
            ));
            report.send(None).unwrap();

            for events in [&[set(1, 1.0)][..], &[], &[]] {
                wait.recv_timeout(Duration::from_secs(5)).unwrap();
                let (status, samples) = render(&mut runtime, ProcessMode::Realtime, events);
                status.unwrap();
                report.send(Some(samples)).unwrap();
            }
            runtime // Transfer teardown back to the control domain.
        });
        let (ticket, resource) = prepared.join().unwrap();
        publisher.try_stage(ticket, resource).unwrap();
        let step = || {
            advance.send(()).unwrap();
            result.recv_timeout(Duration::from_secs(5)).unwrap()
        };
        assert_eq!(step(), None);
        assert!(publisher.take_return().is_none());
        assert_eq!(step(), Some([[3.0, 7.0]; 2]));
        assert_eq!(definition.definition().drops.load(Ordering::Relaxed), 0);

        let superseded = publisher.begin_preparation().unwrap();
        let next = publisher.begin_preparation().unwrap();
        let stale = publisher
            .try_stage(superseded, definition.definition().prepare(&[0.0, 0.0]))
            .unwrap_err();
        assert_eq!(stale.reason, PreparationError::Stale);
        let busy = publisher
            .try_stage(next, definition.definition().prepare(&[5.0, 9.0]))
            .unwrap_err();
        assert_eq!(busy.reason, PreparationError::Busy);
        let Some(PreparedReturn::Retired(retired)) = publisher.take_return() else {
            panic!("the admitted block must return the displaced table");
        };
        assert_eq!(retired.values, [2.0, 4.0]);
        assert!(publisher.take_return().is_none());
        publisher.try_stage(busy.ticket, busy.resource).unwrap();
        let latest = publisher.begin_preparation().unwrap();
        assert_eq!(step(), Some([[7.0; 2]; 2]));
        let Some(PreparedReturn::Unadopted(superseded)) = publisher.take_return() else {
            panic!("supersession must return the submitted table");
        };
        assert_eq!(superseded.values, [5.0, 9.0]);

        publisher
            .try_stage(latest, definition.definition().prepare(&[6.0, 8.0]))
            .unwrap();
        assert_eq!(step(), Some([[8.0; 2]; 2]));
        assert_eq!(definition.definition().drops.load(Ordering::Relaxed), 0);
        let Some(PreparedReturn::Retired(retired_again)) = publisher.take_return() else {
            panic!("the adopted replacement must return the previous active table");
        };
        assert_eq!(retired_again.values, [3.0, 7.0]);
        audio.join().unwrap().deactivate().unwrap();
    });
    assert_eq!(definition.definition().drops.load(Ordering::Relaxed), 5);
}

#[test]
#[allow(clippy::float_cmp, reason = "table entries are exact copied values")]
fn cancellation_racing_an_admitted_block_preserves_the_receipt_and_active_generation() {
    use std::sync::atomic::AtomicBool;

    let definition = BoundComponent::new(Definition::default()).unwrap();
    let mut runtime = runtime(&definition);
    let mut publisher = runtime.attach_prepared_publisher().unwrap();
    let stop = AtomicBool::new(false);
    let deadline = Instant::now() + Duration::from_secs(5);
    thread::scope(|scope| {
        let stop_flag = &stop;
        let audio = scope.spawn(move || {
            let mut runtime = runtime;
            while !stop_flag.load(Ordering::Relaxed) {
                render(&mut runtime, ProcessMode::Realtime, &[]).0.unwrap();
                assert!(Instant::now() < deadline);
                thread::yield_now();
            }
            runtime
        });
        let mut active = 2.0;
        for value in 3..35 {
            let value = f64::from(value);
            let ticket = publisher.begin_preparation().unwrap();
            publisher
                .try_stage(ticket, definition.definition().prepare(&[value; 2]))
                .unwrap();
            publisher.cancel_preparation();
            // No test channel publishes or orders these submissions/returns.
            let receipt = loop {
                if let Some(receipt) = publisher.take_return() {
                    break receipt;
                }
                assert!(Instant::now() < deadline);
                thread::yield_now();
            };
            match receipt {
                PreparedReturn::Retired(old) => {
                    assert_eq!(old.values[0], active);
                    active = value;
                }
                PreparedReturn::Unadopted(rejected) => assert_eq!(rejected.values[0], value),
            }
        }
        stop.store(true, Ordering::Relaxed);
        let mut runtime = audio.join().unwrap();
        assert_eq!(
            render(&mut runtime, ProcessMode::Realtime, &[]).1,
            [[active; 2]; 2]
        );
        runtime.deactivate().unwrap();
    });
    assert_eq!(definition.definition().drops.load(Ordering::Relaxed), 33);
}

#[test]
#[allow(clippy::float_cmp, reason = "table entries are exact copied values")]
fn accepted_load_and_reset_invalidate_shared_requests_and_custom_load_closes_the_activation() {
    let definition = BoundComponent::new(Definition::default()).unwrap();
    let mut runtime = runtime(&definition);
    let saved = runtime.state_document().unwrap();
    let mut publisher = runtime.attach_prepared_publisher().unwrap();
    let ticket = publisher.begin_preparation().unwrap();
    assert!(
        runtime
            .apply_state(&definition, &StateDocument::new("test.other", 1).unwrap())
            .is_err()
    );
    let invalid = publisher
        .try_stage(ticket, definition.definition().prepare(&[3.0]))
        .unwrap_err();
    assert_eq!(invalid.reason, PreparationError::Incompatible);
    publisher
        .try_stage(invalid.ticket, definition.definition().prepare(&[3.0, 7.0]))
        .unwrap();
    runtime.apply_state(&definition, &saved).unwrap();
    assert_eq!(
        render(&mut runtime, ProcessMode::Realtime, &[]).1,
        [[2.0; 2]; 2]
    );
    assert!(matches!(
        publisher.take_return(),
        Some(PreparedReturn::Unadopted(_))
    ));

    let ticket = publisher.begin_preparation().unwrap();
    let heap = HeapProbe::start();
    runtime.reset().unwrap();
    heap.assert_empty();
    let rejected = publisher
        .try_stage(ticket, definition.definition().prepare(&[3.0, 7.0]))
        .unwrap_err();
    assert_eq!(rejected.reason, PreparationError::Stale);

    let ticket = publisher.begin_preparation().unwrap();
    publisher
        .try_stage(ticket, definition.definition().prepare(&[7.0, 9.0]))
        .unwrap();
    let mut bank = StateDocument::new("test.live-table", 1).unwrap();
    bank.insert(StateEntry::parameter("index", StateValue::Float(1.0)))
        .unwrap();
    bank.insert(StateEntry::new("state/bank", StateValue::Boolean(true)))
        .unwrap();
    runtime.apply_state(&definition, &bank).unwrap();
    runtime.reset().unwrap();
    assert!(runtime.restart_requested());
    assert_eq!(
        publisher.begin_preparation().unwrap_err(),
        PreparationError::Closed
    );
    assert_eq!(
        render(&mut runtime, ProcessMode::Realtime, &[set(0, 1.0)]).1,
        [[2.0; 2]; 2]
    );
    assert!(matches!(
        publisher.take_return(),
        Some(PreparedReturn::Unadopted(_))
    ));
    assert_eq!(runtime.state_document().unwrap(), bank);

    runtime.deactivate().unwrap();
    activate(&mut runtime, &definition);
    assert_eq!(
        render(&mut runtime, ProcessMode::Realtime, &[]).1,
        [[11.0; 2]; 2]
    );
    let mut next = runtime.attach_prepared_publisher().unwrap();
    let _fresh = next.begin_preparation().unwrap();
    let retired_activation = next
        .try_stage(rejected.ticket, rejected.resource)
        .unwrap_err();
    assert_eq!(retired_activation.reason, PreparationError::Stale);
}

#[test]
#[allow(clippy::float_cmp, reason = "table entries are exact copied values")]
fn teardown_reclaims_abandoned_objects_without_another_callback() {
    enum Stop {
        PublisherFirst,
        QueuedSubmission,
        UnreadReturn,
    }
    for stop in [
        Stop::PublisherFirst,
        Stop::QueuedSubmission,
        Stop::UnreadReturn,
    ] {
        let definition = BoundComponent::new(Definition::default()).unwrap();
        let mut runtime = runtime(&definition);
        let mut publisher = runtime.attach_prepared_publisher().unwrap();
        let ticket = publisher.begin_preparation().unwrap();
        publisher
            .try_stage(ticket, definition.definition().prepare(&[3.0, 7.0]))
            .unwrap();
        if matches!(stop, Stop::PublisherFirst) {
            drop(publisher);
            // The queued result must not be adopted or released on this callback.
            assert_eq!(
                render(&mut runtime, ProcessMode::Realtime, &[]).1,
                [[2.0; 2]; 2]
            );
            assert_eq!(definition.definition().drops.load(Ordering::Relaxed), 0);
            drop(runtime);
        } else {
            if matches!(stop, Stop::UnreadReturn) {
                assert_eq!(
                    render(&mut runtime, ProcessMode::Realtime, &[]).1,
                    [[3.0; 2]; 2]
                );
            }
            drop(runtime);
            assert_eq!(
                publisher.begin_preparation().unwrap_err(),
                PreparationError::Closed
            );
            assert_eq!(definition.definition().drops.load(Ordering::Relaxed), 1);
            drop(publisher);
        }
        assert_eq!(definition.definition().drops.load(Ordering::Relaxed), 2);
    }
}
