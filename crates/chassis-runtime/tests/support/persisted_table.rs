//! Public-entry probes for the persisted table client and its owned packet.
#![allow(
    clippy::float_cmp,
    reason = "table values and selected coordinates are exact"
)]

use chassis_runtime::{
    controls::{ControlError, ControlNotification, ControlValue, GestureStatus},
    parameters::ParameterAutomationError,
    prepared::PreparationError,
    process::ProcessBlockError,
    runtime::{BoundComponent, PreparedState, StatePreparationError, StateValidationError},
};

use super::{
    ChannelBuffer, ChannelBufferSlice, ChoiceIndex, DEFAULT_EFFECT_CONFIGURATION, HeapProbe,
    InputEndpoint, InstanceProcessError, InstanceRuntime, MAIN_INPUT_INDEX, MAIN_OUTPUT_INDEX,
    OutputEndpoint, ParameterEvent, ParameterEventValue, ParameterEvents, ParameterIndex,
    ProcessContext, ProcessMode, TransportSnapshot, process_config,
    resource_state::{TableComponent, TableProcessor, document, table},
};

const INDEX: ParameterIndex = ParameterIndex::new(0);

fn runtime(component: &BoundComponent<TableComponent>) -> InstanceRuntime<TableProcessor> {
    let mut runtime = component.instantiate();
    activate(&mut runtime, component);
    runtime
}

fn activate(
    runtime: &mut InstanceRuntime<TableProcessor>,
    component: &BoundComponent<TableComponent>,
) {
    runtime
        .activate(component, process_config(), DEFAULT_EFFECT_CONFIGURATION)
        .unwrap();
}

fn render(
    runtime: &mut InstanceRuntime<TableProcessor>,
    events: &[ParameterEvent],
    change: Option<&mut PreparedState<[u8; 2]>>,
) -> (Result<(), InstanceProcessError>, [[f64; 2]; 2]) {
    let (mut left, mut right) = ([-1.0; 2], [-1.0; 2]);
    let mut buffers = [
        ChannelBuffer::in_place(
            InputEndpoint::new(MAIN_INPUT_INDEX, 0),
            OutputEndpoint::new(MAIN_OUTPUT_INDEX, 0),
            &mut left,
            2,
        )
        .unwrap(),
        ChannelBuffer::in_place(
            InputEndpoint::new(MAIN_INPUT_INDEX, 1),
            OutputEndpoint::new(MAIN_OUTPUT_INDEX, 1),
            &mut right,
            2,
        )
        .unwrap(),
    ];
    let mut source = ChannelBufferSlice::new(&mut buffers);
    let context = ProcessContext::new(
        ProcessMode::Realtime,
        &TransportSnapshot::UNKNOWN,
        ParameterEvents::new(events, 2, 8).unwrap(),
    );
    let heap = HeapProbe::start();
    let result = if let Some(change) = change {
        runtime.process_source_with_prepared_state(2, context, &mut source, None, change)
    } else {
        runtime.process_source(2, context, &mut source)
    };
    heap.assert_empty();
    (result, [left, right])
}

#[test]
fn foreign_definition_cannot_replace_an_outstanding_state_request() {
    let component = BoundComponent::new(TableComponent::default()).unwrap();
    let foreign = BoundComponent::new(TableComponent::default()).unwrap();
    assert_eq!(component.schema(), foreign.schema());
    let mut runtime = runtime(&component);
    let target = document(0.0, &[3, 7]);
    let mut prepared = runtime
        .begin_state_preparation(&component, &target)
        .unwrap()
        .complete(Box::new([3, 7]))
        .unwrap();
    assert!(matches!(
        runtime.begin_state_preparation(&foreign, &target),
        Err(StatePreparationError::State(
            StateValidationError::ComponentBindingMismatch
        ))
    ));
    assert_eq!(
        render(&mut runtime, &[], Some(&mut prepared)),
        (Ok(()), [[3.0; 2]; 2])
    );
    assert_eq!(runtime.state_document().unwrap(), target);
}

#[test]
fn admitted_block_commits_the_matching_pair_and_completes_against_its_own_scratch() {
    let component = BoundComponent::new(TableComponent::default()).unwrap();
    let mut runtime = runtime(&component);
    runtime
        .parameters_mut()
        .set_normalized("index", 0.25)
        .unwrap();
    let (gesture, _) = runtime.controls().begin(INDEX).unwrap();
    let old = runtime.state_document().unwrap();
    let target = document(0.375, &[3, 7]);

    let mismatch = runtime
        .begin_state_preparation(&component, &target)
        .unwrap();
    let Err(mismatch) = mismatch.complete(Box::new([7, 3])) else {
        panic!("the prepared table must represent this document, not just fit the layout");
    };
    assert_eq!(*mismatch, [7, 3]);

    runtime.set_modulation(INDEX, 0.0625).unwrap();
    let request = runtime
        .begin_state_preparation(&component, &target)
        .unwrap();
    let mut prepared = std::thread::spawn(move || {
        let resource = Box::new(*table(request.custom_state()).unwrap());
        request.complete(resource).unwrap()
    })
    .join()
    .unwrap();
    assert!(
        runtime
            .begin_state_preparation(&component, &document(0.5, &[9]))
            .is_err()
    );
    assert_eq!(runtime.state_document().unwrap(), old);
    runtime.set_modulation(INDEX, 0.125).unwrap(); // newer than preparation
    assert_eq!(render(&mut runtime, &[], None), (Ok(()), [[2.0; 2]; 2]));

    // Valid with the old normalized anchor, but the candidate is plain state.
    let unanchored = [ParameterEvent::normalized_linear(1, INDEX, 1.0)];
    let (result, output) = render(&mut runtime, &unanchored, Some(&mut prepared));
    assert!(matches!(
        result,
        Err(InstanceProcessError::InvalidBlock(
            ProcessBlockError::InvalidParameterEvents(
                ParameterAutomationError::MissingSourceCoordinate { .. }
            )
        ))
    ));
    assert_eq!(output, [[-1.0; 2]; 2]);
    assert!(!prepared.is_adopted());
    assert_eq!(runtime.state_document().unwrap(), old);
    assert_eq!(
        runtime.control_observation(INDEX).unwrap().gesture(),
        GestureStatus::Active
    );

    let timed = [ParameterEvent::normalized_set(1, INDEX, 0.25)];
    assert_eq!(
        render(&mut runtime, &timed, Some(&mut prepared)),
        (Ok(()), [[7.0, 3.0]; 2])
    );
    assert!(prepared.is_adopted());
    assert!(!runtime.restart_requested());
    assert_eq!(runtime.state_document().unwrap(), document(0.25, &[3, 7]));
    assert_eq!(runtime.modulation(INDEX), Some(0.125));
    let observed = runtime.control_observation(INDEX).unwrap();
    assert_eq!(observed.normalized_coordinate(), Some(0.25));
    assert_eq!(observed.gesture(), GestureStatus::Stale);
    assert!(matches!(
        runtime
            .controls()
            .change(&gesture, ControlValue::Normalized(0.0)),
        Err(ControlError::StateReplaced)
    ));
    let end = runtime.controls().end(&gesture).unwrap();
    assert_eq!(
        end.notifications().collect::<Vec<_>>(),
        [ControlNotification::End { parameter: INDEX }]
    );
    let (new, _) = runtime.controls().begin(INDEX).unwrap();
    assert!(
        runtime
            .controls()
            .change(&new, ControlValue::Normalized(0.25))
            .is_ok()
    );
    let new_end = runtime.controls().end(&new).unwrap();
    assert_eq!(
        new_end.notifications().next(),
        Some(ControlNotification::End { parameter: INDEX })
    );

    assert_eq!(
        render(&mut runtime, &[], Some(&mut prepared)),
        (
            Err(InstanceProcessError::StalePreparedState),
            [[-1.0; 2]; 2]
        )
    );
    assert_eq!(render(&mut runtime, &[], None), (Ok(()), [[3.0; 2]; 2]));
    assert_eq!(*prepared.into_resource(), [2, 4]);
}

#[test]
fn reset_and_competing_replacements_leave_stale_packet_ownership_with_the_caller() {
    enum Invalidate {
        Cancel,
        Reset,
        IdenticalLoad,
        RestartLoad,
        NewRequest,
        NewActivation,
    }
    for invalidation in [
        Invalidate::Cancel,
        Invalidate::Reset,
        Invalidate::IdenticalLoad,
        Invalidate::RestartLoad,
        Invalidate::NewRequest,
        Invalidate::NewActivation,
    ] {
        let component = BoundComponent::new(TableComponent::default()).unwrap();
        let mut runtime = runtime(&component);
        let original = runtime.state_document().unwrap();
        let candidate = document(0.625, &[3, 7]);
        let request = runtime
            .begin_state_preparation(&component, &candidate)
            .unwrap();
        let latest = match invalidation {
            Invalidate::Cancel => {
                runtime.cancel_preparation();
                original
            }
            Invalidate::Reset => {
                let heap = HeapProbe::start();
                runtime.reset().unwrap();
                heap.assert_empty();
                original
            }
            Invalidate::IdenticalLoad => {
                runtime.apply_state(&component, &original).unwrap();
                original
            }
            Invalidate::RestartLoad => {
                let next = document(1.0, &[5, 11]);
                runtime.apply_state(&component, &next).unwrap();
                assert!(runtime.restart_requested());
                assert!(matches!(
                    runtime.begin_state_preparation(&component, &candidate),
                    Err(StatePreparationError::Preparation(
                        PreparationError::ReactivationPending
                    ))
                ));
                next
            }
            Invalidate::NewRequest => {
                let _newer = runtime
                    .begin_state_preparation(&component, &candidate)
                    .unwrap();
                original
            }
            Invalidate::NewActivation => {
                runtime.deactivate().unwrap();
                activate(&mut runtime, &component);
                let _newer = runtime
                    .begin_state_preparation(&component, &candidate)
                    .unwrap();
                original
            }
        };
        // A late worker can finish preparing; only the runtime can adopt.
        let mut stale = request.complete(Box::new([3, 7])).unwrap();
        assert_eq!(
            render(&mut runtime, &[], Some(&mut stale)),
            (
                Err(InstanceProcessError::StalePreparedState),
                [[-1.0; 2]; 2]
            )
        );
        assert!(!stale.is_adopted());
        assert_eq!(*stale.into_resource(), [3, 7]);
        assert_eq!(runtime.state_document().unwrap(), latest);
        assert_eq!(render(&mut runtime, &[], None), (Ok(()), [[2.0; 2]; 2]));
    }
}

#[test]
fn dsp_failure_after_adoption_keeps_the_new_generation_without_timed_endpoints() {
    let component = BoundComponent::new(TableComponent {
        fail_after_dsp: true,
        ..TableComponent::default()
    })
    .unwrap();
    let mut runtime = runtime(&component);
    let candidate = document(0.5, &[3, 7]);
    let mut prepared = runtime
        .begin_state_preparation(&component, &candidate)
        .unwrap()
        .complete(Box::new([3, 7]))
        .unwrap();
    runtime.set_modulation(INDEX, 0.125).unwrap();
    let events = [
        ParameterEvent::normalized_set(1, INDEX, 0.25),
        ParameterEvent::modulation(1, INDEX, 0.0),
        ParameterEvent::set(
            1,
            ParameterIndex::new(1),
            ParameterEventValue::Choice(ChoiceIndex::new(0)),
        ),
    ];
    let (result, output) = render(&mut runtime, &events, Some(&mut prepared));
    assert!(matches!(result, Err(InstanceProcessError::Processor(_))));
    assert_eq!(output, [[7.0, 3.0]; 2]);
    assert!(prepared.is_adopted());
    assert_eq!(
        render(&mut runtime, &[], Some(&mut prepared)).0,
        Err(InstanceProcessError::ActivationFailed)
    );
    assert_eq!(runtime.state_document().unwrap(), candidate);
    assert_eq!(runtime.modulation(INDEX), Some(0.125));
    assert_eq!(
        runtime
            .control_observation(INDEX)
            .unwrap()
            .normalized_coordinate(),
        None
    );
    assert_eq!(*prepared.into_resource(), [2, 4]);
    runtime.deactivate().unwrap();
}
