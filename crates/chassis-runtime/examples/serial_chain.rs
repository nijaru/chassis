//! Run a prepared stereo gain/delay/gain chain offline and by callback blocks.

use std::{convert::Infallible, error::Error, num::NonZeroU32};

use chassis_runtime::{
    audio::DEFAULT_EFFECT_CONFIGURATION,
    automation::{ParameterEvent, ParameterEventValue, ParameterEvents},
    composition::{SerialChain, StereoStage},
    parameters::{FloatParameter, ParameterDescriptor, ParameterStore},
    process::{ActivationConfig, ProcessBlock, ProcessConfig, ProcessContext, ProcessMode},
    runtime::{
        BoundComponent, Component, LatencySamples, Process, ProcessError, Processor, TailLength,
    },
    schema::{ComponentId, ComponentSchema, ComponentSchemaError, StateSchemaVersion},
    state::StateEntry,
    transport::TransportSnapshot,
};

const FRAMES: u32 = 8;

struct Gain;
struct GainProcessor(FloatParameter);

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

struct Delay(usize);
struct DelayProcessor {
    gain: GainProcessor,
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
        if !(1..=8).contains(&self.0) {
            return Err("unsupported delay");
        }
        Ok(DelayProcessor {
            gain: Gain.activate(config, parameters, state).unwrap(),
            lines: [vec![0.0; self.0], vec![0.0; self.0]],
            position: 0,
        })
    }
}

impl Processor for DelayProcessor {
    fn latency(&self) -> LatencySamples {
        LatencySamples::new(u32::try_from(self.lines[0].len()).unwrap())
    }

    fn tail(&self) -> TailLength {
        TailLength::FiniteSamples(u64::from(self.latency().get()))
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
                std::mem::swap(sample, &mut line[slot]);
            }
        });
        self.position = (self.position + block.frame_count() as usize) % self.lines[0].len();
        Ok(())
    }
}

fn context(mode: ProcessMode, frames: u32, events: &[ParameterEvent]) -> ProcessContext<'_> {
    ProcessContext::new(
        mode,
        &TransportSnapshot::UNKNOWN,
        ParameterEvents::new(events, frames, 1).unwrap(),
    )
}

fn render(mode: ProcessMode, blocks: &[u32]) -> Result<[f64; 16], Box<dyn Error>> {
    let gain = BoundComponent::new(Gain)?;
    let mut first = gain.instantiate();
    first.parameters_mut().set(
        "gain",
        chassis_runtime::parameters::ParameterValue::Float(0.5),
    )?;
    first.activate(
        &gain,
        ProcessConfig::new(48_000.0, None, NonZeroU32::new(FRAMES).unwrap(), 1)?,
        DEFAULT_EFFECT_CONFIGURATION,
    )?;
    let delay = BoundComponent::new(Delay(3))?;
    let mut middle = delay.instantiate();
    middle
        .activate(
            &delay,
            ProcessConfig::new(48_000.0, None, NonZeroU32::new(FRAMES).unwrap(), 1)?,
            DEFAULT_EFFECT_CONFIGURATION,
        )
        .map_err(|error| format!("{error:?}"))?;
    let mut last = gain.instantiate();
    last.parameters_mut().set(
        "gain",
        chassis_runtime::parameters::ParameterValue::Float(0.25),
    )?;
    last.activate(
        &gain,
        ProcessConfig::new(48_000.0, None, NonZeroU32::new(FRAMES).unwrap(), 1)?,
        DEFAULT_EFFECT_CONFIGURATION,
    )?;

    let trim = first.parameters().float_parameter("gain")?.index();
    let mut audio = [0.0; 16];
    audio[12] = 1.0;
    let mut chain = SerialChain::new([
        &mut first as &mut dyn StereoStage<f64>,
        &mut middle,
        &mut last,
    ])?;
    let mut start = 0;
    for &frames in blocks {
        let end = start + frames as usize;
        let event = (start..end).contains(&4).then(|| {
            ParameterEvent::set(
                4 - u32::try_from(start).unwrap(),
                trim,
                ParameterEventValue::Float(0.75),
            )
        });
        let contexts = [
            context(mode, frames, event.as_slice()),
            context(mode, frames, &[]),
            context(mode, frames, &[]),
        ];
        let mut right = audio[start..end].to_vec();
        let mut stereo = [&mut audio[start..end], &mut right];
        chain.process(frames, &contexts, &mut stereo)?;
        start = end;
    }
    drop(chain);
    first.deactivate()?;
    middle.deactivate()?;
    last.deactivate()?;
    Ok(audio)
}

fn main() -> Result<(), Box<dyn Error>> {
    let offline = render(ProcessMode::Offline, &[8, 8])?;
    let callback = render(ProcessMode::Realtime, &[4, 6, 5, 1])?;
    assert_eq!(offline, callback);
    assert_eq!(offline[15], 0.75 * 0.25);
    println!("Serial chain rendered the delayed impulse identically in both schedules.");
    Ok(())
}
