//! Nonzero-latency exported CLAP component used to qualify host PDC alignment.
//!
//! The stereo delay reports 64 samples by default (128 at 88.2 kHz and
//! above). The Long Delay parameter requests reactivation from DSP; the
//! independent custom state field exercises reactivation on state load.
//! Neither path changes the active delay before the host reactivates it.

use core::convert::Infallible;

use chassis_clap::{ClapExport, SingleComponentEntry, clack_export_entry};
use chassis_runtime::{
    audio::{AudioPortIndex, MAIN_INPUT, MAIN_OUTPUT},
    parameters::{FloatParameter, ParameterDescriptor, ParameterStore},
    process::{ActivationConfig, ProcessBlock},
    runtime::{Component, ComponentStateError, LatencySamples, Process, Processor, TailLength},
    state::{StateEntry, StateValue},
};

const LONG_DELAY: &str = "long-delay";
const STATE_LONG_DELAY: &str = "state/long-delay";

fn delay_samples(long: bool) -> u32 {
    if long { 128 } else { 64 }
}

struct DelayedProbeEffect;

impl Default for DelayedProbeEffect {
    fn default() -> Self {
        Self
    }
}

impl Component for DelayedProbeEffect {
    type Processor = DelayedProcessor;
    type ActivationError = Infallible;

    fn schema(
        &self,
    ) -> Result<
        chassis_runtime::schema::ComponentSchema,
        chassis_runtime::schema::ComponentSchemaError,
    > {
        chassis_runtime::schema::ComponentSchema::stereo_effect_with_state(
            chassis_runtime::schema::ComponentId::new("org.nijaru.chassis.delayed-probe")
                .expect("semantic component identity is valid"),
            chassis_runtime::schema::StateSchemaVersion::new(1),
            vec![
                ParameterDescriptor::float(LONG_DELAY, "Long Delay", 0.0, 1.0, 0.0)
                    .expect("probe parameter is valid"),
            ],
        )
    }

    fn default_custom_state(&self) -> Vec<StateEntry> {
        vec![StateEntry::new(
            STATE_LONG_DELAY,
            StateValue::Boolean(false),
        )]
    }

    fn validate_custom_state(&self, custom: &[StateEntry]) -> Result<(), ComponentStateError> {
        match custom {
            [entry]
                if entry.key() == STATE_LONG_DELAY
                    && matches!(entry.value(), StateValue::Boolean(_)) =>
            {
                Ok(())
            }
            _ => Err(ComponentStateError::UnsupportedCustomState),
        }
    }

    fn activate(
        &self,
        config: &ActivationConfig<'_>,
        parameters: &ParameterStore,
        custom_state: &[StateEntry],
    ) -> Result<Self::Processor, Self::ActivationError> {
        let long_delay = parameters
            .float_parameter(LONG_DELAY)
            .expect("probe parameter exists");
        let forced_long = config.process().sample_rate() >= 88_200.0
            || custom_state[0].value() == &StateValue::Boolean(true);
        let samples = delay_samples(
            forced_long || long_delay.value(parameters).expect("schema-local handle") >= 0.5,
        );
        let length = usize::try_from(samples).expect("probe latency fits usize");
        Ok(DelayedProcessor {
            latency: LatencySamples::new(samples),
            long_delay,
            forced_long,
            restart: false,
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
    latency: LatencySamples,
    long_delay: FloatParameter,
    forced_long: bool,
    restart: bool,
    main_input: AudioPortIndex,
    main_output: AudioPortIndex,
    delay: [Vec<f32>; 2],
    positions: [usize; 2],
}

impl Processor for DelayedProcessor {
    fn tail(&self) -> TailLength {
        TailLength::FiniteSamples(u64::from(self.latency.get()))
    }

    fn latency(&self) -> LatencySamples {
        self.latency
    }

    fn restart_requested(&self) -> bool {
        self.restart
    }

    fn reset(&mut self) {
        for line in &mut self.delay {
            line.fill(0.0);
        }
        self.positions.fill(0);
    }
}

impl Process<f32> for DelayedProcessor {
    fn process(
        &mut self,
        block: &mut ProcessBlock<'_, f32>,
    ) -> Result<(), chassis_runtime::runtime::ProcessError> {
        let long = self.forced_long
            || self
                .long_delay
                .value(block.parameters())
                .expect("schema-local handle")
                >= 0.5;
        self.restart |= delay_samples(long) != self.latency.get();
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
                .expect("main channel is an in-place pair")
            {
                std::mem::swap(sample, &mut delay[*position]);
                // Flush subnormal output to zero: denormals can trigger large
                // CPU penalties on some processors, and hosts fuzz with
                // subnormal input. Input subnormals are flushed on the way
                // out of the delay line, so both directions are covered.
                if sample.is_subnormal() {
                    *sample = 0.0;
                }
                *position += 1;
                if *position == delay.len() {
                    *position = 0;
                }
            }
        });
        Ok(())
    }
}

impl ClapExport for DelayedProbeEffect {
    type Component = Self;

    fn create_component() -> Self {
        Self
    }

    const CLAP_DESCRIPTOR: chassis_clap::ClapDescriptor = chassis_clap::ClapDescriptor {
        features: &[c"audio-effect", c"stereo"],
        vendor: "Nijaru",
        version: env!("CARGO_PKG_VERSION"),
        description: "Stereo delay probe for Chassis latency compensation qualification",
        ..chassis_clap::ClapDescriptor::new(
            "com.nijaru.chassis.delayed-probe",
            "Chassis Delayed Probe",
        )
    };
    const CLAP_PARAMETER_IDS: &'static [(&'static str, u32)] = &[(LONG_DELAY, 0)];
    const CLAP_MAX_PARAMETER_EVENTS: u32 = 512;
}

clack_export_entry!(SingleComponentEntry<DelayedProbeEffect>);
