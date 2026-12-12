//! In-process CLAP host coverage for process frame-count bounds.

#[path = "support/inputs.rs"]
mod inputs;

use std::convert::Infallible;

use chassis_clap::{ClapExport, SingleComponentEntry};
use chassis_runtime::{
    audio::{AudioPortIndex, MAIN_INPUT, MAIN_OUTPUT},
    process::{ActivationConfig, ProcessBlock},
    runtime::{Component, Process, Processor},
};
use clack_host::{factory::plugin::PluginFactory, prelude::*};

#[derive(Default)]
struct FrameProbe;

impl Component for FrameProbe {
    type Processor = FrameProcessor;
    type ActivationError = Infallible;

    fn schema(
        &self,
    ) -> Result<
        chassis_runtime::schema::ComponentSchema,
        chassis_runtime::schema::ComponentSchemaError,
    > {
        chassis_runtime::schema::ComponentSchema::stereo_effect_with_state(
            chassis_runtime::schema::ComponentId::new("org.nijaru.chassis.semantic.crates.chassis-clap.tests.host-frame-bounds.frameprobe")
                .expect("semantic component identity is valid"),
            chassis_runtime::schema::StateSchemaVersion::new(1),
            vec![],
        )
    }

    fn activate(
        &self,
        config: &ActivationConfig<'_>,
        _parameters: &chassis_runtime::parameters::ParameterStore,
        _custom_state: &[chassis_runtime::state::StateEntry],
    ) -> Result<Self::Processor, Self::ActivationError> {
        Ok(FrameProcessor {
            main_input: config
                .schema()
                .audio_port_index(&MAIN_INPUT)
                .expect("default effect schema has main input"),
            main_output: config
                .schema()
                .audio_port_index(&MAIN_OUTPUT)
                .expect("default effect schema has main output"),
        })
    }
}

struct FrameProcessor {
    main_input: AudioPortIndex,
    main_output: AudioPortIndex,
}

impl Processor for FrameProcessor {}

impl Process<f32> for FrameProcessor {
    fn process(
        &mut self,
        block: &mut ProcessBlock<'_, f32>,
    ) -> Result<(), chassis_runtime::runtime::ProcessError> {
        block.for_each_channel(|mut channel| {
            if channel
                .input_endpoint()
                .is_some_and(|endpoint| endpoint.port_index() == self.main_input)
                && channel
                    .output_endpoint()
                    .is_some_and(|endpoint| endpoint.port_index() == self.main_output)
            {
                let _ = channel.copy_input_to_output();
            }
        });
        Ok(())
    }
}

impl ClapExport for FrameProbe {
    type Component = Self;

    fn create_component() -> Self {
        Self
    }

    const CLAP_DESCRIPTOR: chassis_clap::ClapDescriptor = chassis_clap::ClapDescriptor {
        features: &[c"audio-effect", c"stereo"],
        version: env!("CARGO_PKG_VERSION"),
        ..chassis_clap::ClapDescriptor::new("org.nijaru.chassis.frame-probe", "Chassis Frame Probe")
    };
}

struct TestHostShared;
struct TestHostMainThread;
struct TestHostAudioProcessor;
struct TestHostHandlers;

impl SharedHandler<'_> for TestHostShared {
    fn request_restart(&self) {}
    fn request_process(&self) {}
    fn request_callback(&self) {}
}

impl MainThreadHandler<'_> for TestHostMainThread {}
impl AudioProcessorHandler<'_> for TestHostAudioProcessor {}

impl HostHandlers for TestHostHandlers {
    type Shared<'a> = TestHostShared;
    type MainThread<'a> = TestHostMainThread;
    type AudioProcessor<'a> = TestHostAudioProcessor;
}

fn process_frames(
    processor: &mut StartedPluginAudioProcessor<TestHostHandlers>,
    frame_count: usize,
) -> Result<(), PluginInstanceError> {
    let mut main_inputs = [vec![1.0_f32; frame_count], vec![1.0_f32; frame_count]];
    let mut sidechain_inputs = [vec![0.0_f32; frame_count], vec![0.0_f32; frame_count]];
    let mut outputs = [vec![0.0_f32; frame_count], vec![0.0_f32; frame_count]];
    let mut input_ports = crate::inputs::StereoInputs::new();
    let mut output_ports = AudioPorts::with_capacity(2, 1);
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
        channels: AudioPortBufferType::f32_output_only(outputs.iter_mut().map(Vec::as_mut_slice)),
        latency: 0,
    }]);
    let input_events = EventBuffer::with_capacity(0);
    let mut output_events = EventBuffer::with_capacity(0);

    processor
        .process(
            &input_audio,
            &mut output_audio,
            &input_events.as_input(),
            &mut output_events.as_output(),
            None,
            None,
        )
        .map(|_| ())
}

#[test]
fn clap_process_accepts_activation_frame_extremes_and_rejects_over_bound_blocks() {
    let entry = PluginEntry::load_from_clack::<SingleComponentEntry<FrameProbe>>(c"")
        .expect("static frame probe entry loads");
    let descriptor = entry
        .get_factory::<PluginFactory>()
        .expect("plugin factory exists")
        .plugin_descriptor(0)
        .expect("frame probe descriptor exists");
    let host_info = HostInfo::new("chassis-test", "", "", "").expect("host info is valid");
    let mut plugin = PluginInstance::<TestHostHandlers>::new(
        |()| TestHostShared,
        |_| TestHostMainThread,
        &entry,
        descriptor.id().expect("frame probe id is valid"),
        &host_info,
    )
    .expect("frame probe instantiates");

    let processor = plugin
        .activate(
            |_, _| TestHostAudioProcessor,
            PluginAudioConfiguration {
                sample_rate: 48_000.0,
                min_frames_count: 1,
                max_frames_count: 512,
            },
        )
        .expect("frame probe activates");
    let mut processor = processor.start_processing().expect("processing starts");

    process_frames(&mut processor, 1).expect("minimum frame block succeeds");
    process_frames(&mut processor, 512).expect("maximum frame block succeeds");
    assert!(process_frames(&mut processor, 513).is_err());

    plugin.deactivate(processor.stop_processing());
}
