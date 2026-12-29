//! Shared example processors, not part of the SDK.
use std::convert::Infallible;

use chassis_dsp::delay::DelayLine;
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
    lines: [DelayLine<f64>; 2],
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
        let line = || {
            DelayLine::new(self.latency + self.echo_after).map_err(|_| "delay allocation failed")
        };
        Ok(DelayProcessor {
            gain: Gain.activate(config, parameters, state).unwrap(),
            latency: self.latency,
            lines: [line()?, line()?],
        })
    }
}

impl Processor for DelayProcessor {
    fn latency(&self) -> LatencySamples {
        LatencySamples::new(u32::try_from(self.latency).unwrap())
    }

    fn tail(&self) -> TailLength {
        TailLength::FiniteSamples(u64::try_from(self.lines[0].delay()).unwrap())
    }

    fn reset(&mut self) {
        for line in &mut self.lines {
            line.reset();
        }
    }
}

impl Process<f64> for DelayProcessor {
    fn process(&mut self, block: &mut ProcessBlock<'_, f64>) -> Result<(), ProcessError> {
        self.gain.process(block)?;
        block.for_each_channel(|mut channel| {
            let index = channel.output_endpoint().unwrap().channel() as usize;
            let line = &mut self.lines[index];
            let output = channel.output_mut().unwrap();
            if line.delay() == self.latency {
                line.process(output);
            } else {
                for sample in output {
                    let direct = line.tap(self.latency).expect("prepared direct tap");
                    *sample = direct + 0.5 * line.process_sample(*sample);
                }
            }
        });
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
