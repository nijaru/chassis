//! In-process proof of bounded restart requests and durable parameter publication.

#[path = "support/inputs.rs"]
mod inputs;

use chassis_runtime::parameters::{ParameterDescriptor, ParameterStore, ParameterValue};
use clack_host::events::event_types::ParamValueEvent;
use std::{
    convert::Infallible,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use chassis_clap::{ClapExport, SingleComponentEntry};
use chassis_runtime::{
    audio::{AudioPortIndex, MAIN_INPUT, MAIN_OUTPUT},
    process::{ActivationConfig, ProcessBlock},
    runtime::{Component, LatencySamples, Process, Processor},
};
use clack_extensions::latency::{HostLatency, HostLatencyImpl, PluginLatency};
use clack_host::{factory::plugin::PluginFactory, prelude::*};

struct DelayedProbe {
    parameters: Vec<ParameterDescriptor>,
}
impl Default for DelayedProbe {
    fn default() -> Self {
        Self {
            parameters: vec![ParameterDescriptor::float("phase", "Phase", 0.0, 1.0, 0.0).unwrap()],
        }
    }
}

impl Component for DelayedProbe {
    type Processor = DelayedProcessor;
    type ActivationError = Infallible;

    fn schema(
        &self,
    ) -> Result<
        chassis_runtime::schema::ComponentSchema,
        chassis_runtime::schema::ComponentSchemaError,
    > {
        chassis_runtime::schema::ComponentSchema::stereo_effect_with_state(
            chassis_runtime::schema::ComponentId::new(
                "org.nijaru.chassis.semantic.crates.chassis-clap.tests.host-restart.delayedprobe",
            )
            .expect("semantic component identity is valid"),
            chassis_runtime::schema::StateSchemaVersion::new(1),
            self.parameters.clone(),
        )
    }

    fn activate(
        &self,
        config: &ActivationConfig<'_>,
        parameters: &ParameterStore,
        _custom_state: &[chassis_runtime::state::StateEntry],
    ) -> Result<Self::Processor, Self::ActivationError> {
        let samples = if parameters.get("phase") == Some(&ParameterValue::Float(1.0)) {
            128
        } else {
            64
        };
        let length = usize::try_from(samples).expect("test latency fits usize");
        Ok(DelayedProcessor {
            restart: false,
            latency: LatencySamples::new(samples),
            main_input: config
                .schema()
                .audio_port_index(&MAIN_INPUT)
                .expect("default effect schema has main input"),
            main_output: config
                .schema()
                .audio_port_index(&MAIN_OUTPUT)
                .expect("default effect schema has main output"),
            delay: [vec![0.0; length], vec![0.0; length]],
            positions: [0, 0],
        })
    }
}

struct DelayedProcessor {
    restart: bool,
    latency: LatencySamples,
    main_input: AudioPortIndex,
    main_output: AudioPortIndex,
    delay: [Vec<f32>; 2],
    positions: [usize; 2],
}

impl Processor for DelayedProcessor {
    fn restart_requested(&self) -> bool {
        self.restart
    }
    fn latency(&self) -> LatencySamples {
        self.latency
    }
}

impl Process<f32> for DelayedProcessor {
    fn process(
        &mut self,
        block: &mut ProcessBlock<'_, f32>,
    ) -> Result<(), chassis_runtime::runtime::ProcessError> {
        // A single-frame call injects a terminal error after a latency request.
        if block.frame_count() == 1 {
            return Err(chassis_runtime::runtime::ProcessError::Message(
                "injected failure",
            ));
        }
        let desired = if block.parameters().get("phase") == Some(&ParameterValue::Float(1.0)) {
            128
        } else {
            64
        };
        self.restart |= desired != self.latency.get();
        block.for_each_channel(|mut channel| {
            let is_main = channel
                .input_endpoint()
                .is_some_and(|endpoint| endpoint.port_index() == self.main_input)
                && channel
                    .output_endpoint()
                    .is_some_and(|endpoint| endpoint.port_index() == self.main_output);
            if !is_main {
                return;
            }

            let index = usize::try_from(
                channel
                    .output_endpoint()
                    .expect("main channel has an output endpoint")
                    .channel(),
            )
            .expect("channel index fits usize");
            let delay = &mut self.delay[index];
            let position = &mut self.positions[index];
            for sample in channel
                .copy_input_to_output()
                .expect("main channel has input and output")
            {
                std::mem::swap(sample, &mut delay[*position]);
                *position += 1;
                if *position == delay.len() {
                    *position = 0;
                }
            }
        });
        Ok(())
    }
}

impl ClapExport for DelayedProbe {
    type Component = Self;

    fn create_component() -> Self {
        Self::default()
    }

    const CLAP_MAX_PARAMETER_EVENTS: u32 = 1;
    const CLAP_PARAMETER_IDS: &'static [(&'static str, u32)] = &[("phase", 17)];
    const CLAP_DESCRIPTOR: chassis_clap::ClapDescriptor = chassis_clap::ClapDescriptor {
        features: &[c"audio-effect", c"stereo"],
        version: env!("CARGO_PKG_VERSION"),
        ..chassis_clap::ClapDescriptor::new(
            "org.nijaru.chassis.delayed-probe",
            "Chassis Delayed Probe",
        )
    };
}

struct TestHostShared(Arc<AtomicUsize>);
struct TestHostMainThread;
struct TestHostAudioProcessor;
struct TestHostHandlers;

impl SharedHandler<'_> for TestHostShared {
    fn request_restart(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
    fn request_process(&self) {}
    fn request_callback(&self) {}
}

impl MainThreadHandler<'_> for TestHostMainThread {}
impl AudioProcessorHandler<'_> for TestHostAudioProcessor {}
impl HostLatencyImpl for TestHostMainThread {
    fn changed(&self) {}
}

impl HostHandlers for TestHostHandlers {
    type Shared<'a> = TestHostShared;
    type MainThread<'a> = TestHostMainThread;
    type AudioProcessor<'a> = TestHostAudioProcessor;

    fn declare_extensions(builder: &mut HostExtensions<Self>, _shared: &Self::Shared<'_>) {
        builder.register::<HostLatency>();
    }
}

fn process_impulse(
    processor: &mut StartedPluginAudioProcessor<TestHostHandlers>,
    frame_count: usize,
) -> Result<[Vec<f32>; 2], clack_host::plugin::PluginInstanceError> {
    let mut main_inputs = [vec![0.0_f32; frame_count], vec![0.0_f32; frame_count]];
    for channel in &mut main_inputs {
        channel[0] = 1.0;
    }
    let mut sidechain_inputs = [vec![0.0_f32; frame_count], vec![0.0_f32; frame_count]];
    let mut outputs = [vec![0.0_f32; frame_count], vec![0.0_f32; frame_count]];
    let mut input_ports = crate::inputs::StereoInputs::new();
    let mut output_ports = AudioPorts::with_capacity(2, 1);
    {
        let input_audio = input_ports.with_input_buffers([
            AudioPortBuffer {
                channels: AudioPortBufferType::f32_input_only(
                    main_inputs.iter_mut().map(InputChannel::variable),
                ),
                latency: 0,
            },
            AudioPortBuffer {
                channels: AudioPortBufferType::f32_input_only(
                    sidechain_inputs.iter_mut().map(InputChannel::variable),
                ),
                latency: 0,
            },
        ]);
        let mut output_audio = output_ports.with_output_buffers([AudioPortBuffer {
            channels: AudioPortBufferType::f32_output_only(
                outputs.iter_mut().map(Vec::as_mut_slice),
            ),
            latency: 0,
        }]);
        let mut input_events = EventBuffer::with_capacity(1);
        input_events.push(&ParamValueEvent::new(
            0,
            ClapId::new(17),
            Pckn::match_all(),
            1.0,
        ));
        let mut output_events = EventBuffer::with_capacity(0);
        processor.process(
            &input_audio,
            &mut output_audio,
            &input_events.as_input(),
            &mut output_events.as_output(),
            None,
            None,
        )?;
    }
    Ok(outputs)
}

#[test]
fn restart_is_bounded_and_reactivation_uses_published_parameters() {
    let entry = PluginEntry::load_from_clack::<SingleComponentEntry<DelayedProbe>>(c"")
        .expect("static delayed probe entry loads");
    let descriptor = entry
        .get_factory::<PluginFactory>()
        .expect("plugin factory exists")
        .plugin_descriptor(0)
        .expect("delayed probe descriptor exists");
    let host_info = HostInfo::new("chassis-test", "", "", "").expect("host info is valid");
    let requests = Arc::new(AtomicUsize::new(0));
    let mut plugin = PluginInstance::<TestHostHandlers>::new(
        |()| TestHostShared(Arc::clone(&requests)),
        |_| TestHostMainThread,
        &entry,
        descriptor.id().expect("delayed probe id is valid"),
        &host_info,
    )
    .expect("delayed probe instantiates");

    let processor = plugin
        .activate(
            |_, _| TestHostAudioProcessor,
            PluginAudioConfiguration {
                sample_rate: 48_000.0,
                min_frames_count: 1,
                max_frames_count: 128,
            },
        )
        .expect("delayed probe activates");
    let plugin_handle = plugin.plugin_handle();
    let latency = plugin_handle
        .get_extension::<PluginLatency>()
        .expect("delayed probe exports latency")
        .get(&plugin_handle);
    assert_eq!(latency, 64);

    let mut processor = processor.start_processing().expect("processing starts");
    let outputs = process_impulse(&mut processor, 128).unwrap();
    for channel in outputs {
        assert!(
            channel[..64]
                .iter()
                .all(|sample| sample.abs() <= f32::EPSILON)
        );
        assert!((channel[64] - 1.0).abs() <= f32::EPSILON);
        assert!(
            channel[65..]
                .iter()
                .all(|sample| sample.abs() <= f32::EPSILON)
        );
    }

    process_impulse(&mut processor, 128).unwrap();
    process_impulse(&mut processor, 128).unwrap();
    assert_eq!(requests.load(Ordering::Relaxed), 1);
    // A restart is already outstanding. Failure must not request a second one.
    assert!(process_impulse(&mut processor, 1).is_err());
    assert_eq!(requests.load(Ordering::Relaxed), 1);
    assert_eq!(latency, 64);
    let handle = plugin.plugin_handle();
    assert_eq!(
        handle
            .get_extension::<PluginLatency>()
            .unwrap()
            .get(&handle),
        64
    );
    plugin.deactivate(processor.stop_processing());
    let processor = plugin
        .activate(
            |_, _| TestHostAudioProcessor,
            PluginAudioConfiguration {
                sample_rate: 48_000.0,
                min_frames_count: 1,
                max_frames_count: 128,
            },
        )
        .unwrap();
    let handle = plugin.plugin_handle();
    assert_eq!(
        handle
            .get_extension::<PluginLatency>()
            .unwrap()
            .get(&handle),
        128
    );
    let mut processor = processor.start_processing().unwrap();
    process_impulse(&mut processor, 128).unwrap();
    assert_eq!(requests.load(Ordering::Relaxed), 1);
    plugin.deactivate(processor.stop_processing());
}

#[test]
fn state_load_requests_restart_before_processing_and_reactivation_uses_loaded_state() {
    use chassis_runtime::state::{StateDocument, StateEntry, StateValue};
    use clack_extensions::state::PluginState;
    let entry = PluginEntry::load_from_clack::<SingleComponentEntry<DelayedProbe>>(c"").unwrap();
    let host_info = HostInfo::new("chassis-test", "", "", "").unwrap();
    let requests = Arc::new(AtomicUsize::new(0));
    let mut plugin = PluginInstance::<TestHostHandlers>::new(
        |()| TestHostShared(Arc::clone(&requests)),
        |_| TestHostMainThread,
        &entry,
        c"org.nijaru.chassis.delayed-probe",
        &host_info,
    )
    .unwrap();
    let config = PluginAudioConfiguration {
        sample_rate: 48_000.0,
        min_frames_count: 1,
        max_frames_count: 128,
    };
    let processor = plugin
        .activate(|_, _| TestHostAudioProcessor, config)
        .unwrap();
    let handle = plugin.plugin_handle();
    let state = handle.get_extension::<PluginState>().unwrap();
    assert!(state.load(&handle, &mut b"invalid".as_slice()).is_err());
    assert_eq!(requests.load(Ordering::Relaxed), 0);
    let schema = DelayedProbe::default().schema().unwrap();
    let identity = schema.state_identity().unwrap();
    let mut document = StateDocument::new(
        identity.component().as_str(),
        identity.schema_version().get(),
    )
    .unwrap();
    document
        .insert(StateEntry::new("parameter/phase", StateValue::Float(1.0)))
        .unwrap();
    let encoded = document.encode().unwrap();
    state.load(&handle, &mut encoded.as_slice()).unwrap();
    assert_eq!(requests.load(Ordering::Relaxed), 1);
    assert_eq!(
        handle
            .get_extension::<PluginLatency>()
            .unwrap()
            .get(&handle),
        64
    );
    plugin.deactivate(processor);
    let processor = plugin
        .activate(|_, _| TestHostAudioProcessor, config)
        .unwrap();
    let handle = plugin.plugin_handle();
    assert_eq!(
        handle
            .get_extension::<PluginLatency>()
            .unwrap()
            .get(&handle),
        128
    );
    plugin.deactivate(processor);
}
