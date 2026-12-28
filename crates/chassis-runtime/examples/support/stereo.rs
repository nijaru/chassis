//! Shared example processors, not part of the SDK.
use std::convert::Infallible;

use chassis_runtime::{
    automation::{ParameterEvent, ParameterEvents},
    parameters::{FloatParameter, ParameterDescriptor, ParameterStore},
    process::{ActivationConfig, ProcessBlock, ProcessContext, ProcessMode},
    runtime::{Component, LatencySamples, Process, ProcessError, Processor, TailLength},
    schema::{ComponentId, ComponentSchema, ComponentSchemaError, StateSchemaVersion},
    state::StateEntry,
    transport::TransportSnapshot,
};

pub struct Gain;
pub struct GainProcessor(FloatParameter);

impl Component for Gain {
    type Processor = GainProcessor;
    type ActivationError = Infallible;

    fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
        schema("org.nijaru.chassis.example.serial-gain")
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

fn schema(id: &str) -> Result<ComponentSchema, ComponentSchemaError> {
    ComponentSchema::stereo_effect_with_state(
        ComponentId::new(id).unwrap(),
        StateSchemaVersion::new(1),
        vec![ParameterDescriptor::float("gain", "Gain", 0.0, 1.0, 1.0).unwrap()],
    )
}

impl Processor for GainProcessor {}

impl Process<f64> for GainProcessor {
    fn process(&mut self, block: &mut ProcessBlock<'_, f64>) -> Result<(), ProcessError> {
        let gain = self.0.cursor(block)?;
        block.try_for_each_channel(|mut channel| {
            let mut gain = gain.clone();
            channel.try_map_samples(|frame, sample| Ok(sample * gain.value_at(frame)?))
        })
    }
}

pub struct Delay {
    pub latency: usize,
    /// Zero disables the half-level echo.
    pub echo_after: usize,
}

impl Delay {
    pub fn pure(latency: usize) -> Self {
        Self {
            latency,
            echo_after: 0,
        }
    }
}

pub struct DelayProcessor {
    gain: GainProcessor,
    latency: usize,
    lines: [Vec<f64>; 2],
    position: usize,
}

impl Component for Delay {
    type Processor = DelayProcessor;
    type ActivationError = &'static str;

    fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
        schema("org.nijaru.chassis.example.serial-delay")
    }

    fn activate(
        &self,
        config: &ActivationConfig<'_>,
        parameters: &ParameterStore,
        state: &[StateEntry],
    ) -> Result<DelayProcessor, &'static str> {
        if !(1..=8).contains(&self.latency) || self.echo_after > 8 {
            return Err("unsupported delay");
        }
        let length = self.latency + self.echo_after;
        Ok(DelayProcessor {
            gain: Gain.activate(config, parameters, state).unwrap(),
            latency: self.latency,
            lines: [vec![0.0; length], vec![0.0; length]],
            position: 0,
        })
    }
}

impl Processor for DelayProcessor {
    fn latency(&self) -> LatencySamples {
        LatencySamples::new(u32::try_from(self.latency).unwrap())
    }

    fn tail(&self) -> TailLength {
        TailLength::FiniteSamples(u64::try_from(self.lines[0].len()).unwrap())
    }

    fn reset(&mut self) {
        for line in &mut self.lines {
            line.fill(0.0);
        }
        self.position = 0;
    }
}

impl Process<f64> for DelayProcessor {
    fn process(&mut self, block: &mut ProcessBlock<'_, f64>) -> Result<(), ProcessError> {
        self.gain.process(block)?;
        block.for_each_channel(|mut channel| {
            let index = channel.output_endpoint().unwrap().channel() as usize;
            let line = &mut self.lines[index];
            for (frame, sample) in channel.output_mut().unwrap().iter_mut().enumerate() {
                let slot = (self.position + frame) % line.len();
                let direct = (slot + line.len() - self.latency) % line.len();
                let output = if direct == slot {
                    line[slot]
                } else {
                    line[direct] + 0.5 * line[slot]
                };
                line[slot] = *sample;
                *sample = output;
            }
        });
        self.position = (self.position + block.frame_count() as usize) % self.lines[0].len();
        Ok(())
    }
}

pub fn context(mode: ProcessMode, frames: u32, events: &[ParameterEvent]) -> ProcessContext<'_> {
    ProcessContext::new(
        mode,
        &TransportSnapshot::UNKNOWN,
        // These callers supply at most one effective step per frame.
        // The runtime also checks each instance's activation budget.
        ParameterEvents::new(events, frames, frames).unwrap(),
    )
}
