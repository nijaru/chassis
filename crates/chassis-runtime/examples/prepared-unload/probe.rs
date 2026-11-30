//! Dynamically loaded fixture. The native host owns the loader reference.

use std::{
    convert::Infallible,
    num::NonZeroU32,
    panic::catch_unwind,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc::sync_channel,
    },
    thread::{self, ThreadId},
    time::Duration,
};

use chassis_runtime::{
    audio::{AudioPortIndex, DEFAULT_EFFECT_CONFIGURATION},
    automation::ParameterEvents,
    buffer::{ChannelBuffer, InputEndpoint, OutputEndpoint},
    parameters::ParameterStore,
    prepared::{PreparationError, PreparedProcessor, PreparedSlot},
    process::{ActivationConfig, ProcessBlock, ProcessConfig, ProcessContext, ProcessMode},
    runtime::{BoundComponent, Component, InstanceRuntime, Process, ProcessError, Processor},
    schema::{ComponentSchema, ComponentSchemaError},
    state::StateEntry,
    transport::TransportSnapshot,
};

const WAIT: Duration = Duration::from_secs(10);
const INITIAL: u8 = 1;
const ACTIVE: u8 = 2;
const LATE: u8 = 4;
const WRONG_THREAD: u8 = 8;
static RAN_PROBE: AtomicBool = AtomicBool::new(false);

#[derive(Debug)]
struct Reclamation {
    owner: ThreadId,
    dropped: AtomicU8,
}

#[derive(Debug)]
struct Gain {
    scale: f32,
    tag: u8,
    reclamation: Arc<Reclamation>,
}
impl Drop for Gain {
    fn drop(&mut self) {
        let disposition = if thread::current().id() == self.reclamation.owner {
            self.tag
        } else {
            WRONG_THREAD
        };
        self.reclamation
            .dropped
            .fetch_or(disposition, Ordering::Relaxed);
    }
}

struct Definition(Arc<Reclamation>);
impl Component for Definition {
    type Processor = Lookup;
    type ActivationError = Infallible;

    fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
        ComponentSchema::stereo_effect(vec![])
    }

    fn activate(
        &self,
        _: &ActivationConfig<'_>,
        _: &ParameterStore,
        _: &[StateEntry],
    ) -> Result<Lookup, Infallible> {
        Ok(Lookup(PreparedSlot::new(Box::new(Gain {
            scale: 2.0,
            tag: INITIAL,
            reclamation: Arc::clone(&self.0),
        }))))
    }
}

struct Lookup(PreparedSlot<Gain>);
impl Processor for Lookup {}
impl PreparedProcessor for Lookup {
    type Resource = Gain;

    fn prepared_slot(&mut self) -> &mut PreparedSlot<Gain> {
        &mut self.0
    }

    fn preparation_policy(&self) -> impl Fn(&Gain) -> bool + Send + 'static {
        |gain| gain.scale.is_finite()
    }
}

impl Process<f32> for Lookup {
    fn process(&mut self, block: &mut ProcessBlock<'_, f32>) -> Result<(), ProcessError> {
        let scale = self.0.for_block(block).scale;
        block.for_each_channel(|mut channel| {
            for sample in channel.output_mut().unwrap() {
                *sample *= scale;
            }
        });
        Ok(())
    }
}

fn render(mut runtime: InstanceRuntime<Lookup>) -> (InstanceRuntime<Lookup>, [f32; 2]) {
    let input = AudioPortIndex::new(0);
    let output = AudioPortIndex::new(1);
    let mut left = [2.0];
    let mut right = [1.0];
    let mut stereo = [
        ChannelBuffer::in_place(
            InputEndpoint::new(input, 0),
            OutputEndpoint::new(output, 0),
            &mut left,
            1,
        )
        .unwrap(),
        ChannelBuffer::in_place(
            InputEndpoint::new(input, 1),
            OutputEndpoint::new(output, 1),
            &mut right,
            1,
        )
        .unwrap(),
    ];
    let context = ProcessContext::new(
        ProcessMode::Realtime,
        &TransportSnapshot::UNKNOWN,
        ParameterEvents::new(&[], 1, 0).unwrap(),
    );
    runtime.process(1, context, &mut stereo).unwrap();
    (runtime, [left[0], right[0]])
}

fn run_probe() {
    // The host calls this once per load. Persistent state would catch a loader
    // that reports NOLOAD absent but starts the next call on the old image.
    assert!(!RAN_PROBE.swap(true, Ordering::Relaxed));
    let trace = Arc::new(Reclamation {
        owner: thread::current().id(),
        dropped: AtomicU8::new(0),
    });
    let definition = BoundComponent::new(Definition(Arc::clone(&trace))).unwrap();
    let mut runtime = InstanceRuntime::for_component(&definition).unwrap();
    let one = NonZeroU32::MIN;
    runtime
        .activate(
            &definition,
            ProcessConfig::new(48_000.0, Some(one), one, 0).unwrap(),
            DEFAULT_EFFECT_CONFIGURATION,
        )
        .unwrap();
    let mut publisher = runtime.attach_prepared_publisher().unwrap();
    let ticket = publisher.begin_preparation().unwrap();
    publisher
        .try_stage(
            ticket,
            Box::new(Gain {
                scale: 3.0,
                tag: ACTIVE,
                reclamation: Arc::clone(&trace),
            }),
        )
        .unwrap();
    let (mut runtime, output) = thread::spawn(move || render(runtime)).join().unwrap();
    assert_eq!(
        output.map(f32::to_bits),
        [6.0_f32.to_bits(), 3.0_f32.to_bits()]
    );
    assert_eq!(trace.dropped.load(Ordering::Relaxed), 0);
    // Leave the displaced resource in the return lane, for teardown to reclaim.
    let ticket = publisher.begin_preparation().unwrap();
    let (started, running) = sync_channel(0);
    let (finish, waiting) = sync_channel(0);
    let late_trace = Arc::clone(&trace);
    let worker = thread::spawn(move || {
        started.send(()).unwrap();
        waiting.recv_timeout(WAIT).unwrap();
        (
            ticket,
            Box::new(Gain {
                scale: 5.0,
                tag: LATE,
                reclamation: late_trace,
            }),
        )
    });
    running.recv_timeout(WAIT).unwrap();

    // Process/reset access ended at the audio join. Destroy the instance while
    // the worker is still live, then allow the worker to produce its owned result.
    runtime.deactivate().unwrap();
    drop(runtime);
    assert_eq!(trace.dropped.load(Ordering::Relaxed), ACTIVE);
    finish.send(()).unwrap();
    let (ticket, gain) = worker.join().unwrap();
    let rejected = publisher.try_stage(ticket, gain).unwrap_err();
    assert_eq!(rejected.reason, PreparationError::Closed);
    assert_eq!(trace.dropped.load(Ordering::Relaxed), ACTIVE);
    drop(rejected.resource);
    assert_eq!(trace.dropped.load(Ordering::Relaxed), ACTIVE | LATE);
    drop(publisher);
    assert_eq!(
        trace.dropped.load(Ordering::Relaxed),
        INITIAL | ACTIVE | LATE
    );
}

/// Return zero only after joining all workers and reclaiming all results. The
/// host may unload the library only on success; on failure it exits the probe.
#[allow(
    unsafe_code,
    reason = "one namespaced symbol in this qualification dylib"
)]
#[unsafe(no_mangle)]
pub extern "C" fn chassis_prepared_unload_probe() -> i32 {
    i32::from(catch_unwind(run_probe).is_err())
}
