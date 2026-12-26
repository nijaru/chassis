//! Runtime qualification for activation-resolved audio endpoint legality.

use std::{
    convert::Infallible,
    num::NonZeroU32,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};

use chassis_runtime::transport::TransportSnapshot;
use chassis_runtime::{
    audio::{AudioEndpointError, AudioPortIndex, DEFAULT_EFFECT_CONFIGURATION},
    automation::ParameterEvents,
    buffer::{BufferAccessError, ChannelBuffer, InputEndpoint, OutputEndpoint},
    process::{
        ActivationConfig, ProcessBlock, ProcessBufferSource, ProcessConfig, ProcessContext,
        ProcessMode,
    },
    runtime::{
        BoundComponent, Component, InstanceProcessError, InstanceRuntime, Process, ProcessError,
        Processor,
    },
};

const MAIN_INPUT_INDEX: AudioPortIndex = AudioPortIndex::new(0);
const MAIN_OUTPUT_INDEX: AudioPortIndex = AudioPortIndex::new(1);
const SIDECHAIN_INPUT_INDEX: AudioPortIndex = AudioPortIndex::new(2);

struct ProbeComponent {
    process_calls: Arc<AtomicU32>,
}

impl Component for ProbeComponent {
    type Processor = ProbeProcessor;
    type ActivationError = Infallible;

    fn schema(
        &self,
    ) -> Result<
        chassis_runtime::schema::ComponentSchema,
        chassis_runtime::schema::ComponentSchemaError,
    > {
        chassis_runtime::schema::ComponentSchema::stereo_effect(vec![])
    }

    fn activate(
        &self,
        _config: &ActivationConfig<'_>,
        _parameters: &chassis_runtime::parameters::ParameterStore,
        _custom_state: &[chassis_runtime::state::StateEntry],
    ) -> Result<Self::Processor, Self::ActivationError> {
        Ok(ProbeProcessor {
            process_calls: Arc::clone(&self.process_calls),
        })
    }
}

struct ProbeProcessor {
    process_calls: Arc<AtomicU32>,
}

impl Processor for ProbeProcessor {}

impl Process<f32> for ProbeProcessor {
    fn process(&mut self, block: &mut ProcessBlock<'_, f32>) -> Result<(), ProcessError> {
        self.process_calls.fetch_add(1, Ordering::Relaxed);
        block.try_map_stereo(|_, [left, right]| {
            if !left.is_finite() || !right.is_finite() {
                return Err(ProcessError::Message("nonfinite input"));
            }
            Ok([left + right, left - right])
        })
    }
}

fn process_config() -> ProcessConfig {
    ProcessConfig::new(
        48_000.0,
        None,
        NonZeroU32::new(64).expect("maximum is non-zero"),
        0,
    )
    .expect("process configuration is valid")
}

fn process_context(frame_count: u32) -> ProcessContext<'static> {
    ProcessContext::new(
        ProcessMode::Realtime,
        &TransportSnapshot::UNKNOWN,
        ParameterEvents::empty_for_block(frame_count),
    )
}

fn active_runtime() -> (Arc<AtomicU32>, InstanceRuntime<ProbeProcessor>) {
    let process_calls = Arc::new(AtomicU32::new(0));
    let component = BoundComponent::new(ProbeComponent {
        process_calls: Arc::clone(&process_calls),
    })
    .unwrap();
    let mut runtime = component.instantiate();
    runtime
        .activate(&component, process_config(), DEFAULT_EFFECT_CONFIGURATION)
        .expect("activation succeeds");
    (process_calls, runtime)
}

#[test]
fn stereo_helper_rejects_mismatched_planes_without_ending_activation() {
    let (calls, mut runtime) = active_runtime();
    let mut left = [1.0; 2];
    let mut right = [2.0; 3];
    for actual in [1, 3] {
        let result = runtime.process_stereo_in_place(
            process_context(2),
            &mut [&mut left[..], &mut right[..actual]],
        );
        assert_eq!(
            result,
            Err(InstanceProcessError::InvalidBlock(
                chassis_runtime::process::ProcessBlockError::BufferFrameCountMismatch {
                    expected: 2,
                    actual
                }
            ))
        );
    }
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    runtime
        .process_stereo_in_place(process_context(2), &mut [&mut left[..], &mut right[..2]])
        .unwrap();
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}

#[test]
fn valid_dense_endpoints_reach_product_dsp() {
    let (process_calls, mut runtime) = active_runtime();
    let mut left = [1.0_f32];
    let mut right = [2.0_f32];
    // Traversal order is not identity: both channels cover the stereo topology.
    let mut buffers = [
        ChannelBuffer::in_place(
            InputEndpoint::new(MAIN_INPUT_INDEX, 1),
            OutputEndpoint::new(MAIN_OUTPUT_INDEX, 1),
            &mut right,
            1,
        )
        .expect("right buffer is valid"),
        ChannelBuffer::in_place(
            InputEndpoint::new(MAIN_INPUT_INDEX, 0),
            OutputEndpoint::new(MAIN_OUTPUT_INDEX, 0),
            &mut left,
            1,
        )
        .expect("left buffer is valid"),
    ];

    runtime
        .process(1, process_context(1), &mut buffers)
        .expect("valid resolved endpoints process");
    assert_eq!(process_calls.load(Ordering::Relaxed), 1);
}

#[test]
#[allow(clippy::float_cmp, reason = "exact integer sums and differences")]
fn stereo_transform_routes_crossed_in_place_and_split_endpoints() {
    let (_, mut runtime) = active_runtime();
    // Left input shares the right output. Right input and left output are split.
    let mut right = [5., 9.];
    let mut left = [-99.; 2];
    let mut views = [
        ChannelBuffer::output_only(OutputEndpoint::new(MAIN_OUTPUT_INDEX, 0), &mut left, 2)
            .unwrap(),
        ChannelBuffer::in_place(
            InputEndpoint::new(MAIN_INPUT_INDEX, 0),
            OutputEndpoint::new(MAIN_OUTPUT_INDEX, 1),
            &mut right,
            2,
        )
        .unwrap(),
        ChannelBuffer::input_only(InputEndpoint::new(MAIN_INPUT_INDEX, 1), &[2., 4.], 2).unwrap(),
    ];
    runtime.process(2, process_context(2), &mut views).unwrap();
    assert_eq!(left, [7., 13.]);
    assert_eq!(right, [3., 5.]);

    // Each output now aliases the opposite input. Both reads precede either write.
    let mut crossed = [
        ChannelBuffer::in_place(
            InputEndpoint::new(MAIN_INPUT_INDEX, 1),
            OutputEndpoint::new(MAIN_OUTPUT_INDEX, 0),
            &mut left,
            2,
        )
        .unwrap(),
        ChannelBuffer::in_place(
            InputEndpoint::new(MAIN_INPUT_INDEX, 0),
            OutputEndpoint::new(MAIN_OUTPUT_INDEX, 1),
            &mut right,
            2,
        )
        .unwrap(),
    ];
    runtime
        .process(2, process_context(2), &mut crossed)
        .unwrap();
    assert_eq!(left, [10., 18.]);
    assert_eq!(right, [-4., -8.]);
}

#[test]
fn stereo_transform_commits_complete_frames_only_and_propagates_failure() {
    let (_, mut runtime) = active_runtime();
    runtime
        .process_stereo_in_place(process_context(0), &mut [[0_f32; 0]; 2])
        .unwrap();
    let mut planes = [[5., 6., 8.], [2., f32::INFINITY, 1.]];
    assert_eq!(
        runtime.process_stereo_in_place(process_context(3), &mut planes),
        Err(InstanceProcessError::Processor(ProcessError::Message(
            "nonfinite input"
        )))
    );
    assert_eq!(planes, [[7., 6., 8.], [3., f32::INFINITY, 1.]]);
    assert_eq!(
        runtime.process_stereo_in_place(process_context(3), &mut planes),
        Err(InstanceProcessError::ActivationFailed)
    );
}

#[test]
fn stereo_transform_does_not_ignore_an_active_sidechain() {
    use chassis_runtime::audio::{
        AudioIoConfiguration, ChannelLayout, ConfiguredAudioPort, MAIN_INPUT, MAIN_OUTPUT,
        SIDECHAIN_INPUT,
    };
    let component = BoundComponent::new(ProbeComponent {
        process_calls: Arc::new(AtomicU32::new(0)),
    })
    .unwrap();
    let mut runtime = component.instantiate();
    let ports = [MAIN_INPUT, MAIN_OUTPUT, SIDECHAIN_INPUT]
        .map(|key| ConfiguredAudioPort::new(key, ChannelLayout::Stereo));
    runtime
        .activate(
            &component,
            process_config(),
            AudioIoConfiguration::new(&ports),
        )
        .unwrap();
    let mut left = [1.];
    let mut right = [2.];
    let mut views = [
        ChannelBuffer::in_place(
            InputEndpoint::new(MAIN_INPUT_INDEX, 0),
            OutputEndpoint::new(MAIN_OUTPUT_INDEX, 0),
            &mut left,
            1,
        )
        .unwrap(),
        ChannelBuffer::in_place(
            InputEndpoint::new(MAIN_INPUT_INDEX, 1),
            OutputEndpoint::new(MAIN_OUTPUT_INDEX, 1),
            &mut right,
            1,
        )
        .unwrap(),
        ChannelBuffer::input_only(InputEndpoint::new(SIDECHAIN_INPUT_INDEX, 0), &[0.], 1).unwrap(),
        ChannelBuffer::input_only(InputEndpoint::new(SIDECHAIN_INPUT_INDEX, 1), &[0.], 1).unwrap(),
    ];
    assert_eq!(
        runtime.process(1, process_context(1), &mut views),
        Err(InstanceProcessError::Processor(ProcessError::Buffer(
            BufferAccessError::NotStereoEffect
        )))
    );
    assert_eq!([left, right], [[1.], [2.]]);
}

#[test]
fn missing_and_duplicate_endpoints_never_reach_product_dsp() {
    let (process_calls, mut runtime) = active_runtime();
    assert!(
        runtime
            .process::<f32>(1, process_context(1), &mut [])
            .is_err()
    );
    let mut left = [1.0_f32];
    let mut right = [2.0_f32];
    let left = ChannelBuffer::in_place(
        InputEndpoint::new(MAIN_INPUT_INDEX, 0),
        OutputEndpoint::new(MAIN_OUTPUT_INDEX, 0),
        &mut left,
        1,
    )
    .unwrap();
    let right = ChannelBuffer::in_place(
        InputEndpoint::new(MAIN_INPUT_INDEX, 0),
        OutputEndpoint::new(MAIN_OUTPUT_INDEX, 0),
        &mut right,
        1,
    )
    .unwrap();
    let mut buffers = [left, right];
    assert!(
        runtime
            .process(1, process_context(1), &mut buffers[..1])
            .is_err()
    );
    assert!(
        runtime
            .process(1, process_context(1), &mut buffers)
            .is_err()
    );
    assert_eq!(process_calls.load(Ordering::Relaxed), 0);
}

struct RepeatedInputSource {
    visits: std::cell::Cell<usize>,
}

impl ProcessBufferSource<f32> for RepeatedInputSource {
    fn with_channels(
        &mut self,
        visitor: &mut dyn FnMut(&mut dyn Iterator<Item = ChannelBuffer<'_, f32>>),
    ) {
        visitor(&mut (0..100).map(|_| {
            self.visits.set(self.visits.get() + 1);
            ChannelBuffer::input_only(InputEndpoint::new(MAIN_INPUT_INDEX, 0), &[1.0], 1).unwrap()
        }));
    }
}

#[test]
fn repeated_sources_are_rejected_with_activation_bounded_traversal() {
    let (process_calls, mut runtime) = active_runtime();
    let mut source = RepeatedInputSource {
        visits: std::cell::Cell::new(0),
    };
    assert!(
        runtime
            .process_source(1, process_context(1), &mut source)
            .is_err()
    );
    assert_eq!(source.visits.get(), 2);
    assert_eq!(process_calls.load(Ordering::Relaxed), 0);

    source.visits.set(0);
    assert!(matches!(
        runtime.process_source(65, process_context(65), &mut source),
        Err(InstanceProcessError::InvalidBlock(_))
    ));
    assert_eq!(
        source.visits.get(),
        0,
        "reject callback bounds before traversing audio"
    );
}

#[test]
fn inactive_optional_port_is_rejected_before_product_dsp() {
    let (process_calls, mut runtime) = active_runtime();
    let samples = [1.0_f32];
    let mut buffers =
        [
            ChannelBuffer::input_only(InputEndpoint::new(SIDECHAIN_INPUT_INDEX, 0), &samples, 1)
                .expect("buffer is structurally valid"),
        ];

    assert!(matches!(
        runtime.process(1, process_context(1), &mut buffers),
        Err(InstanceProcessError::InvalidAudioEndpoint(
            AudioEndpointError::InactivePort(index)
        )) if index == SIDECHAIN_INPUT_INDEX
    ));
    assert_eq!(process_calls.load(Ordering::Relaxed), 0);
}

#[test]
fn channel_dimensions_are_checked_in_complete_runtime_admission() {
    for output_length in [1, 3] {
        let (process_calls, mut runtime) = active_runtime();
        let input = [1.0_f32; 2];
        let mut output = vec![-1.0_f32; output_length];
        let mut right = [0.0_f32; 2];
        let mut buffers = [
            ChannelBuffer::Separate {
                input: InputEndpoint::new(MAIN_INPUT_INDEX, 0),
                input_samples: &input,
                output: OutputEndpoint::new(MAIN_OUTPUT_INDEX, 0),
                output_samples: &mut output,
            },
            ChannelBuffer::Separate {
                input: InputEndpoint::new(MAIN_INPUT_INDEX, 1),
                input_samples: &input,
                output: OutputEndpoint::new(MAIN_OUTPUT_INDEX, 1),
                output_samples: &mut right,
            },
        ];
        assert_eq!(
            runtime.process(2, process_context(2), &mut buffers),
            Err(InstanceProcessError::InvalidBlock(
                chassis_runtime::process::ProcessBlockError::BufferFrameCountMismatch {
                    expected: 2,
                    actual: output_length
                }
            )),
        );
        assert_eq!(process_calls.load(Ordering::Relaxed), 0);
        assert_eq!(
            output,
            vec![-1.0; output_length],
            "rejection must not enter DSP"
        );
    }
}

#[test]
fn wrong_endpoint_direction_is_rejected_before_product_dsp() {
    let (process_calls, mut runtime) = active_runtime();
    let samples = [1.0_f32];
    let mut buffers =
        [
            ChannelBuffer::input_only(InputEndpoint::new(MAIN_OUTPUT_INDEX, 0), &samples, 1)
                .expect("buffer is structurally valid"),
        ];

    assert!(matches!(
        runtime.process(1, process_context(1), &mut buffers),
        Err(InstanceProcessError::InvalidAudioEndpoint(
            AudioEndpointError::WrongDirection { port, .. }
        )) if port == MAIN_OUTPUT_INDEX
    ));
    assert_eq!(process_calls.load(Ordering::Relaxed), 0);
}

#[test]
fn out_of_range_channel_is_rejected_before_product_dsp() {
    let (process_calls, mut runtime) = active_runtime();
    let samples = [1.0_f32];
    let mut buffers =
        [
            ChannelBuffer::input_only(InputEndpoint::new(MAIN_INPUT_INDEX, 2), &samples, 1)
                .expect("buffer is structurally valid"),
        ];

    assert!(matches!(
        runtime.process(1, process_context(1), &mut buffers),
        Err(InstanceProcessError::InvalidAudioEndpoint(
            AudioEndpointError::ChannelOutOfRange {
                port,
                channel: 2,
                channel_count: 2,
            }
        )) if port == MAIN_INPUT_INDEX
    ));
    assert_eq!(process_calls.load(Ordering::Relaxed), 0);
}

#[test]
fn unknown_dense_port_is_rejected_before_product_dsp() {
    let (process_calls, mut runtime) = active_runtime();
    let samples = [1.0_f32];
    let unknown = AudioPortIndex::new(99);
    let mut buffers = [
        ChannelBuffer::input_only(InputEndpoint::new(unknown, 0), &samples, 1)
            .expect("buffer is structurally valid"),
    ];

    assert!(matches!(
        runtime.process(1, process_context(1), &mut buffers),
        Err(InstanceProcessError::InvalidAudioEndpoint(
            AudioEndpointError::UnknownPort(index)
        )) if index == unknown
    ));
    assert_eq!(process_calls.load(Ordering::Relaxed), 0);
}
