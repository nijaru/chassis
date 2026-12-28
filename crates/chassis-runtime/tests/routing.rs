//! Setup-prepared control, note and sidechain routing checks.

use std::{convert::Infallible, num::NonZeroU32};

use chassis_runtime::{
    audio::{
        AudioIoConfiguration, AudioIoConfigurationSpec, AudioIoPolicy, AudioPortDescriptor,
        AudioPortDirection, AudioPortRole, ChannelLayout, ConfiguredAudioPort,
        DEFAULT_EFFECT_CONFIGURATION, DEFAULT_EFFECT_PORTS, MAIN_INPUT, MAIN_OUTPUT,
        SIDECHAIN_INPUT,
    },
    automation::{ParameterEvent, ParameterEventValue, ParameterEvents},
    buffer::{ChannelBuffer, OutputEndpoint},
    composition::{
        SerialChain, SerialChainError,
        routing::{
            NoteRoute, NoteRoutes, ParameterRoute, ParameterRoutes, RouteError, RoutedInstance,
        },
    },
    events::{
        EventDialect, EventOutputError, EventPortDescriptor, EventPortDirection, EventPortIndex,
        EventPortKey, EventSink, NormalizedValue, NoteAddress, NoteEvent, NoteEventKind,
        NoteEvents, NoteExpression, NoteExpressionKind, NoteId, NoteKey, OutputEvent,
    },
    midi::{MidiEvent, MidiEventLimits, MidiEvents, MidiMessage},
    parameters::{
        FloatParameter, ParameterDescriptor, ParameterIndex, ParameterStore, ParameterValue,
    },
    process::{
        ActivationConfig, ChannelBufferSlice, InputEventIndex, InputEventRef, ProcessBlock,
        ProcessConfig, ProcessContext, ProcessMode,
    },
    runtime::{
        BoundComponent, Component, InstanceLifecycleError, InstanceRuntime, Process, ProcessError,
        Processor, TailLength,
    },
    schema::{ComponentId, ComponentSchema, ComponentSchemaError, StateSchemaVersion},
    state::StateEntry,
    transport::{TransportSnapshot, TransportValues},
};

#[path = "../../test-support/heap.rs"]
mod heap;
use heap::HeapProbe;

struct Gain;
struct GainProcessor(FloatParameter);

impl Component for Gain {
    type Processor = GainProcessor;
    type ActivationError = Infallible;

    fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
        ComponentSchema::stereo_effect_with_state(
            ComponentId::new("test.routing-gain").unwrap(),
            StateSchemaVersion::new(1),
            vec![
                ParameterDescriptor::float("gain", "Gain", 0.0, 1.0, 1.0)
                    .unwrap()
                    .with_global_modulation()
                    .unwrap(),
            ],
        )
    }

    fn activate(
        &self,
        _: &ActivationConfig<'_>,
        parameters: &ParameterStore,
        _: &[StateEntry],
    ) -> Result<GainProcessor, Infallible> {
        Ok(GainProcessor(parameters.float_parameter("gain").unwrap()))
    }
}

impl Processor for GainProcessor {}
impl Process<f64> for GainProcessor {
    fn process(&mut self, block: &mut ProcessBlock<'_, f64>) -> Result<(), ProcessError> {
        let cursor = self.0.cursor(block)?;
        block.try_for_each_channel(|mut channel| {
            let mut gain = cursor.clone();
            channel.try_map_samples(|frame, sample| Ok(sample * gain.value_at(frame)?))
        })
    }
}

const SIDECHAIN_CONFIG: [ConfiguredAudioPort; 3] = [
    ConfiguredAudioPort::new(MAIN_INPUT, ChannelLayout::Stereo),
    ConfiguredAudioPort::new(MAIN_OUTPUT, ChannelLayout::Stereo),
    ConfiguredAudioPort::new(SIDECHAIN_INPUT, ChannelLayout::Stereo),
];

struct SidechainGain;
struct SidechainProcessor {
    input: chassis_runtime::audio::AudioPortIndex,
    output: chassis_runtime::audio::AudioPortIndex,
    sidechain: chassis_runtime::audio::AudioPortIndex,
}

impl Component for SidechainGain {
    type Processor = SidechainProcessor;
    type ActivationError = Infallible;

    fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
        ComponentSchema::new(
            ComponentId::new("test.routing-sidechain").unwrap(),
            StateSchemaVersion::new(1),
            {
                let mut ports = DEFAULT_EFFECT_PORTS.to_vec();
                ports[2].optional = false;
                ports
            },
            AudioIoPolicy::enumerated(vec![AudioIoConfigurationSpec::new(
                SIDECHAIN_CONFIG.to_vec(),
            )]),
            Vec::new(),
            Vec::new(),
        )
    }

    fn activate(
        &self,
        config: &ActivationConfig<'_>,
        _: &ParameterStore,
        _: &[StateEntry],
    ) -> Result<SidechainProcessor, Infallible> {
        Ok(SidechainProcessor {
            input: config.schema().audio_port_index(&MAIN_INPUT).unwrap(),
            output: config.schema().audio_port_index(&MAIN_OUTPUT).unwrap(),
            sidechain: config.schema().audio_port_index(&SIDECHAIN_INPUT).unwrap(),
        })
    }
}

impl Processor for SidechainProcessor {}
impl Process<f64> for SidechainProcessor {
    fn process(&mut self, block: &mut ProcessBlock<'_, f64>) -> Result<(), ProcessError> {
        block.with_channels(|channels| {
            let (mut left, mut right) = (None, None);
            let (mut side_left, mut side_right) = (None, None);
            for channel in channels {
                match channel {
                    ChannelBuffer::Separate {
                        input,
                        input_samples,
                        output,
                        output_samples,
                    } if input.port_index() == self.input && output.port_index() == self.output => {
                        if input.channel() == 0 {
                            left = Some((input_samples, output_samples));
                        } else {
                            right = Some((input_samples, output_samples));
                        }
                    }
                    ChannelBuffer::InputOnly { input, samples }
                        if input.port_index() == self.sidechain =>
                    {
                        if input.channel() == 0 {
                            side_left = Some(samples);
                        } else {
                            side_right = Some(samples);
                        }
                    }
                    _ => panic!("unexpected channel"),
                }
            }
            let (left_in, left_out) = left.unwrap();
            let (right_in, right_out) = right.unwrap();
            let side_left = side_left.unwrap();
            let side_right = side_right.unwrap();
            for frame in 0..left_in.len() {
                left_out[frame] = left_in[frame] * side_left[frame];
                right_out[frame] = right_in[frame] * side_right[frame];
            }
            Ok(())
        })
    }
}

const NOTE_INPUT: &str = "notes.in";
const NOTE_OUTPUT: &str = "notes.out";

fn note_ports() -> Vec<EventPortDescriptor> {
    vec![
        EventPortDescriptor::new(
            EventPortKey::new(NOTE_INPUT),
            "Notes In",
            EventPortDirection::Input,
            &[EventDialect::Notes],
        ),
        EventPortDescriptor::new(
            EventPortKey::new(NOTE_OUTPUT),
            "Notes Out",
            EventPortDirection::Output,
            &[EventDialect::Notes],
        ),
        EventPortDescriptor::new(
            EventPortKey::new("midi.in"),
            "MIDI In",
            EventPortDirection::Input,
            &[EventDialect::Midi1],
        ),
    ]
}
static INSTRUMENT_AUDIO: [AudioPortDescriptor; 1] = [AudioPortDescriptor::new(
    MAIN_OUTPUT,
    "Main Output",
    AudioPortDirection::Output,
    AudioPortRole::Main,
    false,
)];
static INSTRUMENT_CONFIG: [ConfiguredAudioPort; 1] =
    [ConfiguredAudioPort::new(MAIN_OUTPUT, ChannelLayout::Stereo)];

thread_local! { static INSTRUMENT_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

struct Instrument;
struct InstrumentProcessor {
    input: EventPortIndex,
    output: EventPortIndex,
    audio: chassis_runtime::audio::AudioPortIndex,
    gate: bool,
    gain: FloatParameter,
}

impl Component for Instrument {
    type Processor = InstrumentProcessor;
    type ActivationError = Infallible;

    fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
        ComponentSchema::unidentified(
            INSTRUMENT_AUDIO.to_vec(),
            AudioIoPolicy::enumerated(vec![AudioIoConfigurationSpec::new(
                INSTRUMENT_CONFIG.to_vec(),
            )]),
            note_ports(),
            vec![ParameterDescriptor::float("gain", "Gain", 0., 1., 1.).unwrap()],
        )
    }

    fn activate(
        &self,
        config: &ActivationConfig<'_>,
        parameters: &ParameterStore,
        _: &[StateEntry],
    ) -> Result<InstrumentProcessor, Infallible> {
        Ok(InstrumentProcessor {
            input: config
                .schema()
                .event_port_index(&EventPortKey::new(NOTE_INPUT))
                .unwrap(),
            output: config
                .schema()
                .event_port_index(&EventPortKey::new(NOTE_OUTPUT))
                .unwrap(),
            audio: config.schema().audio_port_index(&MAIN_OUTPUT).unwrap(),
            gate: false,
            gain: parameters.float_parameter("gain").unwrap(),
        })
    }
}

impl InstrumentProcessor {
    fn check_mixed_input(&self, block: &ProcessBlock<'_, f64>) {
        assert_eq!(block.transport().values().playing, Some(true));
        let mut ordered = block.ordered_events().unwrap();
        let mut controls = block.parameter_events().iter();
        if let Some(first) = controls.next() {
            assert_eq!(ordered.next(), Some(InputEventRef::Parameter(first)));
        }
        let note = block.note_events().iter().next().unwrap();
        assert_eq!(note.kind().address().port(), Some(self.input));
        assert_eq!(ordered.next(), Some(InputEventRef::Note(note)));
        assert_eq!(ordered.next(), Some(InputEventRef::Midi(mixed_midi())));
        assert_eq!(
            ordered.next(),
            controls.next().map(InputEventRef::Parameter)
        );
        assert_eq!(ordered.next(), None);
    }
}

impl Processor for InstrumentProcessor {
    fn reset(&mut self) {
        self.gate = false;
    }
    fn tail(&self) -> TailLength {
        if self.gate {
            TailLength::Infinite
        } else {
            TailLength::ZERO
        }
    }
}
impl Process<f64> for InstrumentProcessor {
    fn process(&mut self, block: &mut ProcessBlock<'_, f64>) -> Result<(), ProcessError> {
        INSTRUMENT_CALLS.set(INSTRUMENT_CALLS.get() + 1);
        if block.mode() == ProcessMode::BufferedRealtime {
            self.check_mixed_input(block);
        } else {
            assert!(block.ordered_events().is_none());
        }
        let mut gates = [self.gate; NOTE_FRAMES as usize];
        for event in block.note_events().iter() {
            let kind = event.kind();
            if kind.address().port() != Some(self.input) {
                continue;
            }
            match kind {
                NoteEventKind::On { .. } => self.gate = true,
                NoteEventKind::Off { .. }
                | NoteEventKind::Choke { .. }
                | NoteEventKind::End { .. } => {
                    self.gate = false;
                }
                NoteEventKind::Expression { .. } => {}
            }
            gates[event.offset() as usize..].fill(self.gate);
            let address = kind.address();
            let out_address = NoteAddress::new(
                self.output,
                address.note_id(),
                address.channel(),
                address.key(),
            );
            let mapped = match kind {
                NoteEventKind::On { velocity, .. } => NoteEventKind::On {
                    address: out_address,
                    velocity,
                },
                NoteEventKind::Off { velocity, .. } => NoteEventKind::Off {
                    address: out_address,
                    velocity,
                },
                NoteEventKind::Choke { .. } => NoteEventKind::Choke {
                    address: out_address,
                },
                NoteEventKind::Expression { expression, .. } => NoteEventKind::Expression {
                    address: out_address,
                    expression,
                },
                NoteEventKind::End { .. } => NoteEventKind::End {
                    address: out_address,
                },
            };
            match block.try_push_note_event(NoteEvent::new(event.offset(), mapped)) {
                Ok(()) | Err(EventOutputError::NoSink) => {}
                Err(error) => return Err(error.into()),
            }
        }
        let gain = self.gain.cursor(block)?;
        block.for_each_channel(|mut channel| {
            if channel
                .output_endpoint()
                .is_none_or(|endpoint| endpoint.port_index() != self.audio)
            {
                return;
            }
            let mut gain = gain.clone();
            for (offset, sample) in (0..).zip(channel.output_mut().unwrap()) {
                *sample = if gates[offset as usize] {
                    0.5 * gain.value_at(offset).unwrap()
                } else {
                    0.0
                };
            }
        });
        Ok(())
    }
}

#[derive(Default)]
struct Capture {
    events: [Option<NoteEvent>; 8],
    len: usize,
    rejected: usize,
}

impl EventSink for Capture {
    fn try_push(&mut self, event: OutputEvent<'_>) -> Result<(), EventOutputError> {
        let OutputEvent::Note(note) = event else {
            self.rejected += 1;
            return Err(EventOutputError::TargetRejected);
        };
        if self.len >= self.events.len() {
            self.rejected += 1;
            return Err(EventOutputError::LimitExceeded);
        }
        self.events[self.len] = Some(note);
        self.len += 1;
        Ok(())
    }
}

fn config(maximum: u32, events: u32) -> ProcessConfig {
    ProcessConfig::new(48_000.0, None, NonZeroU32::new(maximum).unwrap(), events).unwrap()
}

fn make_gain(events: u32) -> InstanceRuntime<GainProcessor> {
    let component = BoundComponent::new(Gain).unwrap();
    let mut runtime = component.instantiate();
    runtime
        .activate(&component, config(8, events), DEFAULT_EFFECT_CONFIGURATION)
        .unwrap();
    runtime
}

fn gain_index(runtime: &InstanceRuntime<GainProcessor>) -> ParameterIndex {
    runtime.schema().parameter_index("gain").unwrap()
}

#[test]
fn repeated_instances_receive_independent_control_routes() {
    let mut first = make_gain(1);
    let mut second = make_gain(1);
    let first_gain = gain_index(&first);
    let second_gain = gain_index(&second);
    let source_first = ParameterIndex::new(5);
    let source_second = ParameterIndex::new(9);
    let routes = ParameterRoutes::new(
        [
            ParameterRoute::new(source_first, 0, first_gain),
            ParameterRoute::new(source_second, 1, second_gain),
        ],
        1,
    )
    .unwrap();
    let mut chain = SerialChain::with_routes(
        [
            &mut first as &mut dyn chassis_runtime::composition::StereoStage<f64>,
            &mut second,
        ],
        routes,
        None,
    )
    .unwrap();
    let events = [
        ParameterEvent::set(1, source_first, ParameterEventValue::Float(0.5)),
        ParameterEvent::set(3, source_second, ParameterEventValue::Float(0.25)),
    ];
    let parameters = ParameterEvents::new(&events, 4, 4).unwrap();
    let mut audio = [[1.0_f64; 4]; 2];
    let heap = HeapProbe::start();
    chain
        .process_routed(
            4,
            ProcessMode::Offline,
            &TransportSnapshot::UNKNOWN,
            parameters,
            &mut audio,
        )
        .unwrap();
    heap.assert_empty();
    assert_eq!(audio, [[1.0, 0.5, 0.5, 0.125]; 2]);

    // Source events are routed only to their explicit destinations.
    assert!(matches!(
        chain.process_routed(
            4,
            ProcessMode::Offline,
            &TransportSnapshot::UNKNOWN,
            ParameterEvents::new(
                &[ParameterEvent::set(
                    0,
                    ParameterIndex::new(77),
                    ParameterEventValue::Float(0.1)
                )],
                4,
                4,
            )
            .unwrap(),
            &mut audio,
        ),
        Err(SerialChainError::Route(
            RouteError::UnroutedParameter { .. }
        ))
    ));
    drop(chain);
    assert_eq!(
        first.parameters().get("gain"),
        Some(&ParameterValue::Float(0.5))
    );
    assert_eq!(
        second.parameters().get("gain"),
        Some(&ParameterValue::Float(0.25))
    );
    first.deactivate().unwrap();
    second.deactivate().unwrap();
}

#[test]
fn parameter_routes_preserve_order_and_allow_explicit_fanout() {
    let mut first = make_gain(2);
    let mut second = make_gain(2);
    let first_gain = gain_index(&first);
    let second_gain = gain_index(&second);
    let source = ParameterIndex::new(4);
    let routes = ParameterRoutes::new(
        [
            ParameterRoute::new(source, 0, first_gain),
            ParameterRoute::new(source, 1, second_gain),
        ],
        2,
    )
    .unwrap();
    let mut chain = SerialChain::with_routes(
        [
            &mut first as &mut dyn chassis_runtime::composition::StereoStage<f64>,
            &mut second,
        ],
        routes,
        None,
    )
    .unwrap();
    let events = [
        ParameterEvent::set(0, source, ParameterEventValue::Float(0.5)),
        ParameterEvent::set(2, source, ParameterEventValue::Float(0.25)),
    ];
    let parameters = ParameterEvents::new(&events, 4, 4).unwrap();
    let mut audio = [[1.0_f64; 4]; 2];
    chain
        .process_routed(
            4,
            ProcessMode::Offline,
            &TransportSnapshot::UNKNOWN,
            parameters,
            &mut audio,
        )
        .unwrap();
    assert_eq!(audio, [[0.25, 0.25, 0.0625, 0.0625]; 2]);
    drop(chain);
    first.deactivate().unwrap();
    second.deactivate().unwrap();
}

#[test]
fn route_setup_and_capacity_failures_do_not_advance_stages() {
    let mut first = make_gain(1);
    let mut second = make_gain(1);
    let first_gain = gain_index(&first);
    let second_gain = gain_index(&second);
    let source = ParameterIndex::new(3);
    let duplicate = ParameterRoutes::new(
        [
            ParameterRoute::new(source, 0, first_gain),
            ParameterRoute::new(source, 0, first_gain),
        ],
        1,
    );
    assert!(matches!(
        duplicate,
        Err(RouteError::DuplicateParameterRoute { .. })
    ));
    let invalid_routes =
        ParameterRoutes::new([ParameterRoute::new(source, 2, first_gain)], 1).unwrap();
    assert!(matches!(
        SerialChain::with_routes(
            [
                &mut first as &mut dyn chassis_runtime::composition::StereoStage<f64>,
                &mut second,
            ],
            invalid_routes,
            None,
        ),
        Err(SerialChainError::Route(RouteError::StageOutOfRange { .. }))
    ));
    let missing_parameter =
        ParameterRoutes::new([ParameterRoute::new(source, 0, ParameterIndex::new(9))], 1).unwrap();
    assert!(matches!(
        SerialChain::with_routes(
            [
                &mut first as &mut dyn chassis_runtime::composition::StereoStage<f64>,
                &mut second,
            ],
            missing_parameter,
            None,
        ),
        Err(SerialChainError::Route(RouteError::UnknownParameter { .. }))
    ));

    let routes = ParameterRoutes::new([ParameterRoute::new(source, 0, first_gain)], 1).unwrap();
    let mut chain = SerialChain::with_routes(
        [
            &mut first as &mut dyn chassis_runtime::composition::StereoStage<f64>,
            &mut second,
        ],
        routes,
        None,
    )
    .unwrap();
    let too_many = [
        ParameterEvent::set(0, source, ParameterEventValue::Float(0.5)),
        ParameterEvent::set(2, source, ParameterEventValue::Float(0.25)),
    ];
    let mut audio = [[1.0_f64; 4]; 2];
    assert!(matches!(
        chain.process_routed(
            4,
            ProcessMode::Offline,
            &TransportSnapshot::UNKNOWN,
            ParameterEvents::new(&too_many, 4, 4).unwrap(),
            &mut audio,
        ),
        Err(SerialChainError::Route(
            RouteError::ParameterCapacityExceeded { .. }
        ))
    ));
    assert_eq!(audio, [[1.0; 4]; 2]);
    let valid = [ParameterEvent::set(
        0,
        source,
        ParameterEventValue::Float(0.5),
    )];
    let mut retry_audio = [[1.0_f64; 4]; 2];
    chain
        .process_routed(
            4,
            ProcessMode::Offline,
            &TransportSnapshot::UNKNOWN,
            ParameterEvents::new(&valid, 4, 4).unwrap(),
            &mut retry_audio,
        )
        .unwrap();
    assert_eq!(retry_audio, [[0.5; 4]; 2]);
    drop(chain);
    assert_eq!(
        first.parameters().get("gain"),
        Some(&ParameterValue::Float(0.5))
    );
    assert_eq!(
        second.parameters().get("gain"),
        Some(&ParameterValue::Float(1.0))
    );
    let _ = second_gain;
    first.deactivate().unwrap();
    second.deactivate().unwrap();
}

fn make_sidechain(maximum: u32) -> InstanceRuntime<SidechainProcessor> {
    let component = BoundComponent::new(SidechainGain).unwrap();
    let mut runtime = component.instantiate();
    runtime
        .activate(
            &component,
            config(maximum, 0),
            AudioIoConfiguration::new(&SIDECHAIN_CONFIG),
        )
        .unwrap();
    runtime
}

#[test]
fn explicit_sidechain_route_reaches_only_the_designated_stage() {
    let mut gain = make_gain(0);
    let mut side = make_sidechain(8);
    assert!(matches!(
        SerialChain::new([&mut side as &mut dyn chassis_runtime::composition::StereoStage<f64>]),
        Err(SerialChainError::StageNotStereo { stage: 0 })
    ));
    assert!(
        SerialChain::new([&mut gain as &mut dyn chassis_runtime::composition::StereoStage<f64>])
            .is_ok()
    );
    let missing_sidechain = ParameterRoutes::new(std::iter::empty::<ParameterRoute>(), 0).unwrap();
    assert!(matches!(
        SerialChain::with_routes(
            [
                &mut gain as &mut dyn chassis_runtime::composition::StereoStage<f64>,
                &mut side,
            ],
            missing_sidechain,
            Some(0),
        ),
        Err(SerialChainError::Route(RouteError::MissingSidechain { .. }))
    ));
    let out_of_range_routes =
        ParameterRoutes::new(std::iter::empty::<ParameterRoute>(), 0).unwrap();
    assert!(matches!(
        SerialChain::with_routes(
            [
                &mut gain as &mut dyn chassis_runtime::composition::StereoStage<f64>,
                &mut side,
            ],
            out_of_range_routes,
            Some(5),
        ),
        Err(SerialChainError::Route(
            RouteError::SidechainStageOutOfRange { stage: 5 }
        ))
    ));

    let mut gain = make_gain(0);
    let mut side = make_sidechain(8);
    let routes = ParameterRoutes::new(std::iter::empty::<ParameterRoute>(), 0).unwrap();
    let mut chain = SerialChain::with_routes(
        [
            &mut gain as &mut dyn chassis_runtime::composition::StereoStage<f64>,
            &mut side,
        ],
        routes,
        Some(1),
    )
    .unwrap();
    let mut audio = [[2.0_f64; 4]; 2];
    let mut sidechain = [[0.5_f64; 4]; 2];
    let heap = HeapProbe::start();
    chain
        .process_routed_with_sidechain(
            4,
            ProcessMode::Realtime,
            &TransportSnapshot::UNKNOWN,
            ParameterEvents::new(&[], 4, 1).unwrap(),
            &mut audio,
            &mut sidechain,
        )
        .unwrap();
    heap.assert_empty();
    assert_eq!(audio, [[1.0; 4]; 2]);
    assert_eq!(sidechain, [[0.5; 4]; 2]);
    let mut short_sidechain = [[0.5_f64; 3]; 2];
    let mut unchanged = [[2.0_f64; 4]; 2];
    assert!(matches!(
        chain.process_routed_with_sidechain(
            4,
            ProcessMode::Realtime,
            &TransportSnapshot::UNKNOWN,
            ParameterEvents::new(&[], 4, 1).unwrap(),
            &mut unchanged,
            &mut short_sidechain,
        ),
        Err(SerialChainError::Route(
            RouteError::SidechainLengthMismatch { .. }
        ))
    ));
    assert_eq!(unchanged, [[2.0; 4]; 2]);
    drop(chain);
    gain.deactivate().unwrap();
    side.deactivate().unwrap();
}

#[test]
fn manual_sidechain_process_reaches_the_configured_stage() {
    let mut gain = make_gain(0);
    let mut side = make_sidechain(8);
    let mut chain = SerialChain::with_sidechain(
        [
            &mut gain as &mut dyn chassis_runtime::composition::StereoStage<f64>,
            &mut side,
        ],
        1,
    )
    .unwrap();
    let contexts = [
        ProcessContext::new(
            ProcessMode::Offline,
            &TransportSnapshot::UNKNOWN,
            ParameterEvents::new(&[], 4, 1).unwrap(),
        ),
        ProcessContext::new(
            ProcessMode::Offline,
            &TransportSnapshot::UNKNOWN,
            ParameterEvents::new(&[], 4, 1).unwrap(),
        ),
    ];
    let mut audio = [[2.0_f64; 4]; 2];
    let mut sidechain = [[0.5_f64; 4]; 2];
    chain
        .process_with_sidechain(4, &contexts, &mut audio, &mut sidechain)
        .unwrap();
    assert_eq!(audio, [[1.0; 4]; 2]);
    drop(chain);
    gain.deactivate().unwrap();
    side.deactivate().unwrap();
}

const NOTE_FRAMES: u32 = 8;

fn note_key(key: u8) -> NoteKey {
    NoteKey::new(key).unwrap()
}

fn source_note(offset: u32, kind: NoteEventKind) -> NoteEvent {
    NoteEvent::new(offset, kind)
}

fn note_address(port: EventPortIndex, id: u32, key: u8) -> NoteAddress {
    NoteAddress::new(port, Some(NoteId::new(id)), None, Some(note_key(key)))
}

fn make_instrument() -> (
    InstanceRuntime<InstrumentProcessor>,
    EventPortIndex,
    EventPortIndex,
) {
    let component = BoundComponent::new(Instrument).unwrap();
    let mut runtime = component.instantiate();
    runtime
        .activate(
            &component,
            config(NOTE_FRAMES, 2)
                .with_midi_input_limits(MidiEventLimits::new(1, 0))
                .with_max_note_events(8)
                .with_max_output_note_events(8),
            AudioIoConfiguration::new(&INSTRUMENT_CONFIG),
        )
        .unwrap();
    let input = runtime
        .schema()
        .event_port_index(&EventPortKey::new(NOTE_INPUT))
        .unwrap();
    let output = runtime
        .schema()
        .event_port_index(&EventPortKey::new(NOTE_OUTPUT))
        .unwrap();
    (runtime, input, output)
}

#[test]
#[allow(clippy::float_cmp, reason = "routed levels and silence are exact")]
fn combined_route_matches_direct_delivery() {
    for withheld in [false, true] {
        for sink in [false, true] {
            let direct = mixed_pass(false, sink, withheld);
            assert_eq!(
                direct.0,
                if withheld {
                    [0., 0.5, 0.5, 0.5]
                } else {
                    [0., 0.25, 0.25, 0.125]
                }
            );
            assert_eq!(direct.1[0].is_some(), sink);
            assert_eq!(direct, mixed_pass(true, sink, withheld));
        }
    }
}

#[test]
fn rejected_combined_blocks_leave_dsp_and_controls_ready_for_retry() {
    let (mut runtime, input, _) = make_instrument();
    let audio = runtime.schema().audio_port_index(&MAIN_OUTPUT).unwrap();
    let gain = runtime.schema().parameter_index("gain").unwrap();
    let source = EventPortIndex::new(7);
    let routes = NoteRoutes::new([NoteRoute::new(Some(source), input)]).unwrap();
    let mut route = RoutedInstance::new(&mut runtime, routes, 1).unwrap();
    let notes = [source_note(
        0,
        NoteEventKind::On {
            address: note_address(source, 42, 60),
            velocity: NormalizedValue::new(0.75).unwrap(),
        },
    )];
    let events = NoteEvents::new(&notes, 1, 1).unwrap();
    let set = |value| ParameterEvent::set(0, gain, ParameterEventValue::Float(value));
    let valid = [set(0.5)];
    let invalid = [set(2.)];
    let excess = [valid[0]; 3];
    let controls = ParameterEvents::new(&valid, 1, 1).unwrap();
    let context = |parameters, notes| {
        ProcessContext::with_note_events(
            ProcessMode::Realtime,
            &TransportSnapshot::UNKNOWN,
            parameters,
            notes,
        )
    };
    let mut sink = Capture::default();
    let mut left = [0.];
    let mut right = [0.];
    let calls = INSTRUMENT_CALLS.get();
    let probe = HeapProbe::start();
    let mut buffers = [
        ChannelBuffer::output_only(OutputEndpoint::new(audio, 0), &mut left, 1).unwrap(),
        ChannelBuffer::output_only(OutputEndpoint::new(audio, 1), &mut right, 1).unwrap(),
    ];
    for rejected in [
        context(controls, NoteEvents::empty_for_block(0)),
        context(ParameterEvents::empty_for_block(0), events),
        context(ParameterEvents::new(&excess, 1, 3).unwrap(), events),
        context(ParameterEvents::new(&invalid, 1, 1).unwrap(), events).without_parameter_events(),
    ] {
        assert!(
            route
                .process_with_output(1, rejected, &mut buffers, &mut sink)
                .is_err()
        );
        assert_eq!(sink.len, 0);
        assert_eq!(INSTRUMENT_CALLS.get(), calls);
        assert_eq!(
            route.runtime().parameters().get("gain"),
            Some(&ParameterValue::Float(1.))
        );
    }
    route
        .process_with_output(1, context(controls, events), &mut buffers, &mut sink)
        .unwrap();
    assert_eq!(sink.len, 1);
    assert_eq!(left[0].to_bits(), 0.25_f64.to_bits());
    assert_eq!(INSTRUMENT_CALLS.get(), calls + 1);
    let mut empty = [
        ChannelBuffer::output_only(OutputEndpoint::new(audio, 0), &mut [], 0).unwrap(),
        ChannelBuffer::output_only(OutputEndpoint::new(audio, 1), &mut [], 0).unwrap(),
    ];
    route
        .process(
            0,
            context(
                ParameterEvents::empty_for_block(0),
                NoteEvents::empty_for_block(0),
            ),
            &mut empty,
        )
        .unwrap();
    assert_eq!(INSTRUMENT_CALLS.get(), calls + 2);
    assert_eq!(
        route.runtime().parameters().get("gain"),
        Some(&ParameterValue::Float(0.5))
    );
    probe.assert_empty();
}

fn mixed_midi() -> MidiEvent<'static> {
    MidiEvent::new(1, EventPortIndex::new(2), MidiMessage::Short([0xb0, 7, 90]))
}

fn mixed_pass(translate: bool, sink: bool, withheld: bool) -> ([f64; 4], [Option<NoteEvent>; 8]) {
    use InputEventIndex::{Midi, Note, Parameter};
    let (mut runtime, input, _) = make_instrument();
    let audio = runtime.schema().audio_port_index(&MAIN_OUTPUT).unwrap();
    let gain = runtime.schema().parameter_index("gain").unwrap();
    let source = EventPortIndex::new(7);
    let notes = [source_note(
        1,
        NoteEventKind::On {
            address: note_address(if translate { source } else { input }, 42, 60),
            velocity: NormalizedValue::new(0.75).unwrap(),
        },
    )];
    let controls = [
        ParameterEvent::set(1, gain, ParameterEventValue::Float(0.5)),
        ParameterEvent::set(3, gain, ParameterEventValue::Float(0.25)),
    ];
    let midi = [mixed_midi()];
    let transport = TransportSnapshot::new(TransportValues {
        playing: Some(true),
        ..TransportValues::default()
    })
    .unwrap();
    let mut context = ProcessContext::with_events(
        ProcessMode::BufferedRealtime,
        &transport,
        ParameterEvents::new(&controls, 4, 2).unwrap(),
        NoteEvents::new(&notes, 4, 1).unwrap(),
        MidiEvents::new(&midi, 4, 1, 0).unwrap(),
    )
    .with_input_order(&[Parameter(0), Note(0), Midi(0), Parameter(1)])
    .unwrap();
    if withheld {
        context = context.without_parameter_events();
    }
    let mut left = [0.; 4];
    let mut right = [0.; 4];
    let mut buffers = [
        ChannelBuffer::output_only(OutputEndpoint::new(audio, 0), &mut left, 4).unwrap(),
        ChannelBuffer::output_only(OutputEndpoint::new(audio, 1), &mut right, 4).unwrap(),
    ];
    let mut capture = Capture::default();
    let calls = INSTRUMENT_CALLS.get();
    if translate {
        let routes = NoteRoutes::new([NoteRoute::new(Some(source), input)]).unwrap();
        let mut route = RoutedInstance::new(&mut runtime, routes, 1).unwrap();
        let probe = HeapProbe::start();
        if sink {
            route
                .process_with_output(4, context, &mut buffers, &mut capture)
                .unwrap();
        } else {
            route.process(4, context, &mut buffers).unwrap();
        }
        probe.assert_empty();
    } else if sink {
        runtime
            .process_source_with_output(
                4,
                context,
                &mut ChannelBufferSlice::new(&mut buffers),
                &mut capture,
            )
            .unwrap();
    } else {
        runtime.process(4, context, &mut buffers).unwrap();
    }
    assert_eq!(INSTRUMENT_CALLS.get(), calls + 1);
    assert_eq!(
        runtime.parameters().get("gain"),
        Some(&ParameterValue::Float(if withheld { 1. } else { 0.25 }))
    );
    assert_eq!(left.map(f64::to_bits), right.map(f64::to_bits));
    (left, capture.events)
}

#[test]
#[allow(clippy::float_cmp, reason = "routed levels and silence are exact")]
fn routed_reset_matches_a_fresh_pass_without_rebuilding_storage() {
    fn pass(reuse: bool) -> ([f64; 2], [Option<NoteEvent>; 8]) {
        let (mut runtime, input, _) = make_instrument();
        let audio = runtime.schema().audio_port_index(&MAIN_OUTPUT).unwrap();
        let source = EventPortIndex::new(7);
        let routes = NoteRoutes::new([NoteRoute::new(Some(source), input)]).unwrap();
        let mut route = RoutedInstance::new(&mut runtime, routes, 2).unwrap();
        let on = |id| {
            source_note(
                0,
                NoteEventKind::On {
                    address: note_address(source, id, 60),
                    velocity: NormalizedValue::new(0.75).unwrap(),
                },
            )
        };
        let block = |route: &mut RoutedInstance<'_, InstrumentProcessor>,
                     events: &[NoteEvent],
                     sink: &mut Capture| {
            let mut left = [f64::NAN];
            let mut right = [f64::NAN];
            let mut buffers = [
                ChannelBuffer::output_only(OutputEndpoint::new(audio, 0), &mut left, 1).unwrap(),
                ChannelBuffer::output_only(OutputEndpoint::new(audio, 1), &mut right, 1).unwrap(),
            ];
            route.process_with_output(
                1,
                ProcessContext::with_note_events(
                    ProcessMode::Realtime,
                    &TransportSnapshot::UNKNOWN,
                    ParameterEvents::empty_for_block(1),
                    NoteEvents::new(events, 1, 8).unwrap(),
                ),
                &mut buffers,
                sink,
            )?;
            Ok::<_, RouteError>([left[0], right[0]])
        };
        let heap = HeapProbe::start();
        if reuse {
            let mut prior = Capture::default();
            block(&mut route, &[on(1)], &mut prior).unwrap();
            assert_eq!(block(&mut route, &[], &mut prior).unwrap(), [0.5; 2]);
            assert_eq!(route.runtime().active_tail(), Some(TailLength::Infinite));
            route.reset().unwrap();
        }
        let mut sink = Capture::default();
        assert_eq!(route.runtime().active_tail(), Some(TailLength::ZERO));
        assert!(matches!(
            block(&mut route, &[on(2), on(3), on(4)], &mut sink),
            Err(RouteError::NoteCapacityExceeded { maximum: 2, .. })
        ));
        assert_eq!(block(&mut route, &[], &mut sink).unwrap(), [0.; 2]);
        assert_eq!(sink.len, 0);
        let output = block(&mut route, &[on(5), on(6)], &mut sink).unwrap();
        assert_eq!(sink.len, 2);
        for (event, id) in sink.events[..2].iter().zip([5, 6]) {
            assert_eq!(
                event.unwrap().kind().address().note_id(),
                Some(NoteId::new(id))
            );
        }
        // Sink rejection propagates from inside this processor and ends the activation.
        sink.len = sink.events.len();
        assert!(matches!(
            block(&mut route, &[on(7)], &mut sink),
            Err(RouteError::Runtime(_))
        ));
        assert_eq!(route.reset(), Err(InstanceLifecycleError::ActivationFailed));
        heap.assert_empty();
        (output, sink.events)
    }
    let reused = pass(true);
    assert_eq!(reused.0, [0.5; 2]);
    assert_eq!(reused, pass(false));
}

#[test]
#[allow(clippy::float_cmp, reason = "routed levels and silence are exact")]
fn note_route_preserves_identity_offsets_and_output_order() {
    let (mut runtime, input_port, output_port) = make_instrument();
    let source_port = EventPortIndex::new(7);
    let routes = NoteRoutes::new([NoteRoute::new(Some(source_port), input_port)]).unwrap();
    let output_buffer = runtime.schema().audio_port_index(&MAIN_OUTPUT).unwrap();
    let mut route = RoutedInstance::new(&mut runtime, routes, 3).unwrap();
    let expression = NoteExpression::new(NoteExpressionKind::Expression, 0.5).unwrap();
    let events = [
        source_note(
            1,
            NoteEventKind::On {
                address: note_address(source_port, 42, 60),
                velocity: NormalizedValue::new(0.75).unwrap(),
            },
        ),
        source_note(
            3,
            NoteEventKind::Expression {
                address: note_address(source_port, 42, 60),
                expression,
            },
        ),
        source_note(
            5,
            NoteEventKind::Off {
                address: note_address(source_port, 42, 60),
                velocity: NormalizedValue::new(0.25).unwrap(),
            },
        ),
    ];
    let notes = NoteEvents::new(&events, NOTE_FRAMES, 8).unwrap();
    let mut left = [0.0; NOTE_FRAMES as usize];
    let mut right = [0.0; NOTE_FRAMES as usize];
    let mut buffers = [
        ChannelBuffer::output_only(
            OutputEndpoint::new(output_buffer, 0),
            &mut left,
            NOTE_FRAMES,
        )
        .unwrap(),
        ChannelBuffer::output_only(
            OutputEndpoint::new(output_buffer, 1),
            &mut right,
            NOTE_FRAMES,
        )
        .unwrap(),
    ];
    let mut capture = Capture::default();
    let heap = HeapProbe::start();
    route
        .process_with_output(
            NOTE_FRAMES,
            ProcessContext::with_note_events(
                ProcessMode::Realtime,
                &TransportSnapshot::UNKNOWN,
                ParameterEvents::empty_for_block(NOTE_FRAMES),
                notes,
            ),
            &mut buffers,
            &mut capture,
        )
        .unwrap();
    heap.assert_empty();
    assert_eq!(capture.len, 3);
    assert_eq!(capture.rejected, 0);
    assert_eq!(capture.events[0].unwrap().offset(), 1);
    assert_eq!(capture.events[1].unwrap().offset(), 3);
    assert_eq!(capture.events[2].unwrap().offset(), 5);
    for event in capture.events[..3].iter().flatten() {
        assert_eq!(event.kind().address().port(), Some(output_port));
        assert_eq!(event.kind().address().note_id(), Some(NoteId::new(42)));
        assert_eq!(event.kind().address().key(), Some(note_key(60)));
    }
    drop(route);
    assert_eq!(left, [0., 0.5, 0.5, 0.5, 0.5, 0., 0., 0.]);
    assert_eq!(right, left);
    runtime.deactivate().unwrap();
}

#[test]
fn render_routes_boundary_notes_once_in_source_order() {
    use chassis_runtime::render::{RenderPlan, RenderStatus};
    let (mut runtime, input, _) = make_instrument();
    let audio = runtime.schema().audio_port_index(&MAIN_OUTPUT).unwrap();
    let plan = RenderPlan {
        source: 10..18,
        max_frames: runtime.active_config().unwrap().process().max_frames(),
        latency: runtime.active_latency().unwrap(),
        trim_latency: false,
        tail_limit: 0,
    };
    let routes = NoteRoutes::new([NoteRoute::new(Some(input), input)]).unwrap();
    let mut route = RoutedInstance::new(&mut runtime, routes, 3).unwrap();
    let mut capture = Capture::default();
    let report = plan
        .run(
            &[3, 5],
            || false,
            |block| {
                let events: Vec<_> = [(12, 1), (13, 2), (13, 3), (18, 4)]
                    .into_iter()
                    .filter_map(|(position, id)| {
                        Some(source_note(
                            block.offset(position)?,
                            NoteEventKind::On {
                                address: note_address(input, id, 60),
                                velocity: NormalizedValue::new(0.75).unwrap(),
                            },
                        ))
                    })
                    .collect();
                let mut left = [0.0; 5];
                let mut right = [0.0; 5];
                let mut buffers = [
                    ChannelBuffer::output_only(
                        OutputEndpoint::new(audio, 0),
                        &mut left[..block.input.len()],
                        block.frames,
                    )
                    .unwrap(),
                    ChannelBuffer::output_only(
                        OutputEndpoint::new(audio, 1),
                        &mut right[..block.input.len()],
                        block.frames,
                    )
                    .unwrap(),
                ];
                route.process_with_output(
                    block.frames,
                    ProcessContext::with_note_events(
                        ProcessMode::Offline,
                        &TransportSnapshot::UNKNOWN,
                        ParameterEvents::empty_for_block(block.frames),
                        NoteEvents::new(&events, block.frames, 3).unwrap(),
                    ),
                    &mut buffers,
                    &mut capture,
                )?;
                Ok::<_, RouteError>(route.runtime().active_tail().unwrap())
            },
        )
        .unwrap();
    // The source ends with a held note, not a completed release.
    assert_eq!(report.status, RenderStatus::InfiniteTail);
    assert_eq!(capture.len, 3);
    for (event, (offset, id)) in capture
        .events
        .iter()
        .flatten()
        .zip([(2, 1), (0, 2), (0, 3)])
    {
        assert_eq!(event.offset(), offset);
        assert_eq!(event.kind().address().note_id(), Some(NoteId::new(id)));
    }
}

#[test]
#[allow(clippy::float_cmp, reason = "routed levels and silence are exact")]
fn note_routes_reject_duplicates_targets_and_unrouted_events_before_processing() {
    let (mut runtime, input_port, _) = make_instrument();
    let source = EventPortIndex::new(7);
    let audio_port = runtime.schema().audio_port_index(&MAIN_OUTPUT).unwrap();
    assert!(matches!(
        NoteRoutes::new([
            NoteRoute::new(Some(source), input_port),
            NoteRoute::new(Some(source), input_port),
        ]),
        Err(RouteError::DuplicateNoteRoute { .. })
    ));
    for invalid_port in [
        EventPortIndex::new(1),
        EventPortIndex::new(2),
        EventPortIndex::new(99),
    ] {
        let invalid = NoteRoutes::new([NoteRoute::new(Some(source), invalid_port)]).unwrap();
        assert!(matches!(
            RoutedInstance::new(&mut runtime, invalid, 3),
            Err(RouteError::InvalidNoteTarget { .. })
        ));
    }

    let routes = NoteRoutes::new([NoteRoute::new(Some(source), input_port)]).unwrap();
    let mut route = RoutedInstance::new(&mut runtime, routes, 2).unwrap();
    let event = source_note(
        0,
        NoteEventKind::On {
            address: note_address(EventPortIndex::new(8), 1, 60),
            velocity: NormalizedValue::new(0.5).unwrap(),
        },
    );
    let events = [event];
    let notes = NoteEvents::new(&events, NOTE_FRAMES, 4).unwrap();
    let mut left = [0.0; NOTE_FRAMES as usize];
    let mut right = [0.0; NOTE_FRAMES as usize];
    let mut buffers = [
        ChannelBuffer::output_only(OutputEndpoint::new(audio_port, 0), &mut left, NOTE_FRAMES)
            .unwrap(),
        ChannelBuffer::output_only(OutputEndpoint::new(audio_port, 1), &mut right, NOTE_FRAMES)
            .unwrap(),
    ];
    assert!(matches!(
        route.process(
            NOTE_FRAMES,
            ProcessContext::with_note_events(
                ProcessMode::Offline,
                &TransportSnapshot::UNKNOWN,
                ParameterEvents::empty_for_block(NOTE_FRAMES),
                notes
            ),
            &mut buffers,
        ),
        Err(RouteError::UnroutedNotePort { .. })
    ));
    assert_eq!(left, [0.0; NOTE_FRAMES as usize]);
    drop(route);

    let capacity_routes = NoteRoutes::new([NoteRoute::new(Some(source), input_port)]).unwrap();
    let mut capacity_route = RoutedInstance::new(&mut runtime, capacity_routes, 1).unwrap();
    let source_event = source_note(
        0,
        NoteEventKind::On {
            address: note_address(source, 1, 60),
            velocity: NormalizedValue::new(0.5).unwrap(),
        },
    );
    let source_events = [source_event, source_event];
    let notes = NoteEvents::new(&source_events, NOTE_FRAMES, 4).unwrap();
    let mut left = [0.0; NOTE_FRAMES as usize];
    let mut right = [0.0; NOTE_FRAMES as usize];
    let mut buffers = [
        ChannelBuffer::output_only(OutputEndpoint::new(audio_port, 0), &mut left, NOTE_FRAMES)
            .unwrap(),
        ChannelBuffer::output_only(OutputEndpoint::new(audio_port, 1), &mut right, NOTE_FRAMES)
            .unwrap(),
    ];
    assert!(matches!(
        capacity_route.process(
            NOTE_FRAMES,
            ProcessContext::with_note_events(
                ProcessMode::Offline,
                &TransportSnapshot::UNKNOWN,
                ParameterEvents::empty_for_block(NOTE_FRAMES),
                notes
            ),
            &mut buffers,
        ),
        Err(RouteError::NoteCapacityExceeded {
            actual: 2,
            maximum: 1
        })
    ));
    drop(capacity_route);
    runtime.deactivate().unwrap();
}

#[test]
fn wildcard_note_route_preserves_note_identity() {
    let (mut runtime, input_port, output_port) = make_instrument();
    let audio = runtime.schema().audio_port_index(&MAIN_OUTPUT).unwrap();
    let routes = NoteRoutes::new([NoteRoute::new(None, input_port)]).unwrap();
    let mut route = RoutedInstance::new(&mut runtime, routes, 1).unwrap();
    let source =
        NoteAddress::with_optional_port(None, Some(NoteId::new(9)), None, Some(note_key(64)));
    let events = [source_note(
        2,
        NoteEventKind::On {
            address: source,
            velocity: NormalizedValue::new(0.5).unwrap(),
        },
    )];
    let notes = NoteEvents::new(&events, NOTE_FRAMES, 2).unwrap();
    let mut left = [0.0; NOTE_FRAMES as usize];
    let mut right = [0.0; NOTE_FRAMES as usize];
    let mut buffers = [
        ChannelBuffer::output_only(OutputEndpoint::new(audio, 0), &mut left, NOTE_FRAMES).unwrap(),
        ChannelBuffer::output_only(OutputEndpoint::new(audio, 1), &mut right, NOTE_FRAMES).unwrap(),
    ];
    let mut capture = Capture::default();
    route
        .process_with_output(
            NOTE_FRAMES,
            ProcessContext::with_note_events(
                ProcessMode::Offline,
                &TransportSnapshot::UNKNOWN,
                ParameterEvents::empty_for_block(NOTE_FRAMES),
                notes,
            ),
            &mut buffers,
            &mut capture,
        )
        .unwrap();
    assert_eq!(capture.len, 1);
    let emitted = capture.events[0].unwrap();
    assert_eq!(emitted.offset(), 2);
    assert_eq!(emitted.kind().address().port(), Some(output_port));
    assert_eq!(emitted.kind().address().note_id(), Some(NoteId::new(9)));
    assert_eq!(emitted.kind().address().key(), Some(note_key(64)));
    drop(route);
    runtime.deactivate().unwrap();
}
