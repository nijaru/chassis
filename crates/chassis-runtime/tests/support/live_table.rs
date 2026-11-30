//! A direct-embedding client with a transient two-value DSP table. The saved
//! `bank` retains the separate activation/restart contract; it is not this table.

#[cfg(feature = "shared-preparation")]
#[path = "live_table/shared.rs"]
mod shared;

use std::{
    convert::Infallible,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc::sync_channel,
    },
    time::Duration,
};

use chassis_runtime::runtime::BoundComponent;
use chassis_runtime::{
    parameters::{FloatParameter, ParameterStore, ParameterValue},
    prepared::{PreparationError, PreparedProcessor, PreparedSlot},
    runtime::{ComponentStateError, LatencySamples},
    schema::{ComponentId, ComponentSchema, ComponentSchemaError, StateSchemaVersion},
    state::{StateEntry, StateValue},
};

use super::{
    ActivationConfig, ChannelBuffer, Component, DEFAULT_EFFECT_CONFIGURATION, HeapProbe,
    InputEndpoint, InstanceProcessError, InstanceRuntime, MAIN_INPUT_INDEX, MAIN_OUTPUT_INDEX,
    OutputEndpoint, ParameterDescriptor, ParameterEvent, ParameterEventValue, ParameterEvents,
    ParameterIndex, Process, ProcessBlock, ProcessContext, ProcessError, ProcessMode, Processor,
    StateDocument, TransportSnapshot, process_config,
};

#[derive(Debug)]
struct Table {
    values: Vec<f64>,
    drops: Arc<AtomicUsize>,
}
impl Drop for Table {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::Relaxed);
    }
}

#[derive(Default)]
struct Definition {
    drops: Arc<AtomicUsize>,
    fail: bool,
}
impl Definition {
    #[expect(
        clippy::unnecessary_box_returns,
        reason = "the preparation worker owns the allocation"
    )]
    fn prepare(&self, values: &[f64]) -> Box<Table> {
        Box::new(Table {
            values: values.to_vec(),
            drops: Arc::clone(&self.drops),
        })
    }
}
impl Component for Definition {
    type Processor = Lookup;
    type ActivationError = Infallible;

    fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
        ComponentSchema::stereo_effect_with_state(
            ComponentId::new("test.live-table").unwrap(),
            StateSchemaVersion::new(1),
            vec![ParameterDescriptor::float("index", "Index", 0.0, 1.0, 0.0).unwrap()],
        )
    }

    fn default_custom_state(&self) -> Vec<StateEntry> {
        vec![StateEntry::new("state/bank", StateValue::Boolean(false))]
    }

    fn validate_custom_state(&self, custom: &[StateEntry]) -> Result<(), ComponentStateError> {
        match custom {
            [entry]
                if entry.key() == "state/bank"
                    && matches!(entry.value(), StateValue::Boolean(_)) =>
            {
                Ok(())
            }
            _ => Err(ComponentStateError::UnsupportedCustomState),
        }
    }

    fn activate(
        &self,
        _: &ActivationConfig<'_>,
        parameters: &ParameterStore,
        custom: &[StateEntry],
    ) -> Result<Lookup, Infallible> {
        let values = if custom[0].value() == &StateValue::Boolean(true) {
            [5.0, 11.0]
        } else {
            [2.0, 4.0]
        };
        Ok(Lookup {
            table: PreparedSlot::new(self.prepare(&values)),
            index: parameters.float_parameter("index").unwrap(),
            fail: self.fail,
        })
    }
}

struct Lookup {
    table: PreparedSlot<Table>,
    index: FloatParameter,
    fail: bool,
}
impl Processor for Lookup {}
impl PreparedProcessor for Lookup {
    type Resource = Table;

    fn prepared_slot(&mut self) -> &mut PreparedSlot<Table> {
        &mut self.table
    }

    fn preparation_policy(&self) -> impl Fn(&Table) -> bool + Send + 'static {
        |resource| matches!(resource.values.as_slice(), [a, b] if a.is_finite() && b.is_finite())
    }
}
impl Process<f64> for Lookup {
    fn process(&mut self, block: &mut ProcessBlock<'_, f64>) -> Result<(), ProcessError> {
        let table = self.table.for_block(block);
        let cursor = self.index.cursor(block)?;
        block.try_for_each_channel(|mut channel| {
            let mut cursor = cursor.clone();
            for (offset, output) in channel.output_mut().unwrap().iter_mut().enumerate() {
                let index = usize::from(cursor.value_at(u32::try_from(offset).unwrap())? >= 0.5);
                *output = table.values[index];
            }
            Ok::<_, ProcessError>(())
        })?;
        if self.fail {
            return Err(ProcessError::Message(
                "intentional DSP failure after adoption",
            ));
        }
        Ok(())
    }
}

fn activate(runtime: &mut InstanceRuntime<Lookup>, definition: &BoundComponent<Definition>) {
    runtime
        .activate(definition, process_config(), DEFAULT_EFFECT_CONFIGURATION)
        .unwrap();
}
fn runtime(definition: &BoundComponent<Definition>) -> InstanceRuntime<Lookup> {
    let mut runtime = InstanceRuntime::for_component(definition).unwrap();
    activate(&mut runtime, definition);
    runtime
}

fn render(
    runtime: &mut InstanceRuntime<Lookup>,
    mode: ProcessMode,
    events: &[ParameterEvent],
) -> (Result<(), InstanceProcessError>, [[f64; 2]; 2]) {
    let (mut left, mut right) = ([0.0; 2], [0.0; 2]);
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
    let heap = HeapProbe::start();
    let result = runtime.process(2, context(mode, events), &mut buffers);
    heap.assert_empty();
    (result, [left, right])
}

fn context(mode: ProcessMode, events: &[ParameterEvent]) -> ProcessContext<'_> {
    ProcessContext::new(
        mode,
        &TransportSnapshot::UNKNOWN,
        ParameterEvents::new(events, 2, 8).unwrap(),
    )
}

fn set(offset: u32, value: f64) -> ParameterEvent {
    ParameterEvent::set(
        offset,
        ParameterIndex::new(0),
        ParameterEventValue::Float(value),
    )
}

#[test]
#[allow(clippy::float_cmp, reason = "table lookup selects exact copied values")]
fn valid_block_adopts_with_timed_controls_and_reclaims_only_off_callback() {
    let definition = BoundComponent::new(Definition::default()).unwrap();
    let mut runtime = runtime(&definition);
    let ticket = runtime.begin_preparation().unwrap();
    runtime
        .stage_prepared(ticket, definition.definition().prepare(&[3.0, 7.0]))
        .unwrap();
    let heap = HeapProbe::start();
    let invalid = runtime.process::<f64>(2, context(ProcessMode::Realtime, &[]), &mut []);
    heap.assert_empty();
    assert!(matches!(
        invalid,
        Err(InstanceProcessError::InvalidAudioEndpoint(_))
    ));
    assert!(runtime.take_unused_prepared().is_none());
    // Scalar movement while a result is pending does not invalidate it.
    runtime
        .parameters_mut()
        .set("index", ParameterValue::Float(0.25))
        .unwrap();

    let (result, output) = render(&mut runtime, ProcessMode::Realtime, &[set(1, 1.0)]);
    result.unwrap();
    assert_eq!(output, [[3.0, 7.0]; 2]);
    assert_eq!(runtime.active_latency(), Some(LatencySamples::new(0)));
    assert_eq!(
        runtime.parameters().get("index"),
        Some(&ParameterValue::Float(1.0))
    );
    assert_eq!(definition.definition().drops.load(Ordering::Relaxed), 0);

    let ticket = runtime.begin_preparation().unwrap();
    runtime
        .stage_prepared(ticket, definition.definition().prepare(&[5.0, 9.0]))
        .unwrap();
    assert_eq!(
        render(&mut runtime, ProcessMode::Realtime, &[]).1,
        [[7.0; 2]; 2]
    );
    let retired = runtime.take_unused_prepared().unwrap();
    assert_eq!(retired.values, [2.0, 4.0]);
    drop(retired);
    assert_eq!(definition.definition().drops.load(Ordering::Relaxed), 1);
    assert_eq!(
        render(&mut runtime, ProcessMode::Realtime, &[]).1,
        [[9.0; 2]; 2]
    );
    assert_eq!(runtime.take_unused_prepared().unwrap().values, [3.0, 7.0]);
    runtime.deactivate().unwrap();
    assert_eq!(definition.definition().drops.load(Ordering::Relaxed), 3);
}

#[test]
#[allow(clippy::float_cmp, reason = "values are exact table entries")]
fn request_replacement_cancellation_and_load_keep_ownership_explicit() {
    let definition = BoundComponent::new(Definition::default()).unwrap();
    let mut runtime = runtime(&definition);
    let saved = runtime.state_document().unwrap();
    let ticket = runtime.begin_preparation().unwrap();
    let incompatible = runtime
        .stage_prepared(ticket, definition.definition().prepare(&[3.0]))
        .unwrap_err();
    assert_eq!(incompatible.reason, PreparationError::Incompatible);
    assert_eq!(incompatible.resource.values, [3.0]);

    let ticket = runtime.begin_preparation().unwrap();
    runtime
        .stage_prepared(ticket, definition.definition().prepare(&[5.0, 9.0]))
        .unwrap();
    let ticket = runtime.begin_preparation().unwrap();
    let displaced = runtime
        .stage_prepared(ticket, definition.definition().prepare(&[6.0, 8.0]))
        .unwrap()
        .unwrap();
    assert_eq!(displaced.values, [5.0, 9.0]);
    runtime.cancel_preparation();
    assert_eq!(
        render(&mut runtime, ProcessMode::Realtime, &[]).1,
        [[2.0; 2]; 2]
    );
    assert_eq!(runtime.take_unused_prepared().unwrap().values, [6.0, 8.0]);

    let ticket = runtime.begin_preparation().unwrap();
    let foreign_state = StateDocument::new("test.other", 1).unwrap();
    assert!(runtime.apply_state(&definition, &foreign_state).is_err());
    runtime
        .stage_prepared(ticket, definition.definition().prepare(&[3.0, 7.0]))
        .unwrap();
    runtime.apply_state(&definition, &saved).unwrap(); // identical, still invalidates the stage
    assert_eq!(
        render(&mut runtime, ProcessMode::Realtime, &[]).1,
        [[2.0; 2]; 2]
    );
    assert_eq!(runtime.take_unused_prepared().unwrap().values, [3.0, 7.0]);
    assert_eq!(runtime.state_document().unwrap(), saved);
}

#[test]
#[allow(clippy::float_cmp, reason = "values are exact table entries")]
fn reset_invalidates_stage_without_reclaiming_and_custom_load_keeps_restart_gate() {
    let definition = BoundComponent::new(Definition::default()).unwrap();
    let mut runtime = runtime(&definition);
    let ticket = runtime.begin_preparation().unwrap();
    runtime
        .stage_prepared(ticket, definition.definition().prepare(&[3.0, 7.0]))
        .unwrap();
    let heap = HeapProbe::start();
    runtime.reset().unwrap();
    heap.assert_empty();
    assert_eq!(definition.definition().drops.load(Ordering::Relaxed), 0);
    assert_eq!(
        render(&mut runtime, ProcessMode::Realtime, &[]).1,
        [[2.0; 2]; 2]
    );
    assert_eq!(runtime.take_unused_prepared().unwrap().values, [3.0, 7.0]);

    let ticket = runtime.begin_preparation().unwrap();
    let mut replacement = StateDocument::new("test.live-table", 1).unwrap();
    replacement
        .insert(StateEntry::parameter("index", StateValue::Float(1.0)))
        .unwrap();
    replacement
        .insert(StateEntry::new("state/bank", StateValue::Boolean(true)))
        .unwrap();
    runtime.apply_state(&definition, &replacement).unwrap();
    assert!(runtime.restart_requested());
    assert_eq!(
        runtime.begin_preparation().unwrap_err(),
        PreparationError::ReactivationPending
    );
    let rejected = runtime
        .stage_prepared(ticket, definition.definition().prepare(&[3.0, 7.0]))
        .unwrap_err();
    assert_eq!(rejected.reason, PreparationError::ReactivationPending);
    assert_eq!(
        render(&mut runtime, ProcessMode::Realtime, &[set(0, 1.0)]).1,
        [[2.0; 2]; 2]
    );
    assert_eq!(runtime.state_document().unwrap(), replacement);
    runtime.deactivate().unwrap();
    activate(&mut runtime, &definition);
    assert_eq!(
        render(&mut runtime, ProcessMode::Realtime, &[]).1,
        [[11.0; 2]; 2]
    );
}

#[test]
#[allow(clippy::float_cmp, reason = "values are exact table entries")]
fn late_worker_cannot_retarget_new_activation_and_offline_waits_for_selected_result() {
    enum Transition {
        Load,
        Reset,
        Reactivate,
        Destroy,
    }
    for transition in [
        Transition::Load,
        Transition::Reset,
        Transition::Reactivate,
        Transition::Destroy,
    ] {
        let definition = BoundComponent::new(Definition::default()).unwrap();
        let mut runtime = runtime(&definition);
        let ticket = runtime.begin_preparation().unwrap();
        let saved = runtime.state_document().unwrap();
        let (finish, wait) = sync_channel(1);
        let (ticket, table) = std::thread::scope(|scope| {
            let worker = {
                let definition = &definition;
                scope.spawn(move || {
                    wait.recv_timeout(Duration::from_secs(5)).unwrap();
                    (ticket, definition.definition().prepare(&[3.0, 7.0]))
                })
            };
            match transition {
                Transition::Load => runtime.apply_state(&definition, &saved).unwrap(),
                Transition::Reset => runtime.reset().unwrap(),
                Transition::Reactivate => {
                    runtime.deactivate().unwrap();
                    activate(&mut runtime, &definition);
                }
                Transition::Destroy => runtime = self::runtime(&definition),
            }
            // The worker may finish after invalidation and has no runtime borrow.
            finish.send(()).unwrap();
            worker.join().unwrap()
        });
        let selected = runtime.begin_preparation().unwrap();
        assert_eq!(
            runtime.stage_prepared(ticket, table).unwrap_err().reason,
            PreparationError::Stale
        );
        // An explicit join is the offline barrier, not ProcessMode::Offline.
        let table = std::thread::scope(|scope| {
            scope
                .spawn(|| definition.definition().prepare(&[6.0, 8.0]))
                .join()
                .unwrap()
        });
        runtime.stage_prepared(selected, table).unwrap();
        let (result, output) = render(&mut runtime, ProcessMode::Offline, &[set(1, 1.0)]);
        result.unwrap();
        assert_eq!(output, [[6.0, 8.0]; 2]);
    }
}

#[test]
#[allow(clippy::float_cmp, reason = "values are exact table entries")]
fn adoption_before_dsp_error_retires_old_table_but_does_not_commit_controls() {
    let definition = BoundComponent::new(Definition {
        fail: true,
        ..Definition::default()
    })
    .unwrap();
    let mut runtime = runtime(&definition);
    let ticket = runtime.begin_preparation().unwrap();
    runtime
        .stage_prepared(ticket, definition.definition().prepare(&[3.0, 7.0]))
        .unwrap();
    let (result, output) = render(&mut runtime, ProcessMode::Realtime, &[set(1, 1.0)]);
    assert!(matches!(result, Err(InstanceProcessError::Processor(_))));
    assert_eq!(output, [[3.0, 7.0]; 2]);
    assert_eq!(
        runtime.parameters().get("index"),
        Some(&ParameterValue::Float(0.0))
    );
    assert_eq!(definition.definition().drops.load(Ordering::Relaxed), 0);
    runtime.deactivate().unwrap(); // abandon the failed run and destroy both tables off callback
    assert_eq!(definition.definition().drops.load(Ordering::Relaxed), 2);
}
