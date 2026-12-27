//! Stereo gain component for both direct and plug-in use.
use chassis_runtime::{
    parameters::{FloatParameter, FloatSpec, ParameterStore, ParameterStoreError},
    process::{ActivationConfig, ProcessBlock},
    runtime::{Component, Process, ProcessError, Processor},
    schema::{ComponentId, ComponentSchema, ComponentSchemaError, StateSchemaVersion},
    state::StateEntry,
};

pub const GAIN: FloatSpec = FloatSpec::new("gain", "Gain", 0., 1., 1.);

pub struct Gain;

impl Component for Gain {
    type Processor = GainProcessor;
    type ActivationError = ParameterStoreError;

    fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
        ComponentSchema::stereo_main_with_state(
            ComponentId::new("org.nijaru.chassis.example.embedded-gain").unwrap(),
            StateSchemaVersion::new(1),
            vec![GAIN.descriptor()?],
        )
    }

    fn activate(
        &self,
        _: &ActivationConfig<'_>,
        parameters: &ParameterStore,
        _: &[StateEntry],
    ) -> Result<GainProcessor, ParameterStoreError> {
        Ok(GainProcessor(GAIN.resolve(parameters)?))
    }
}

pub struct GainProcessor(FloatParameter);

impl Processor for GainProcessor {}

// The example flushes only subnormal products, preserving the sign of silence.
// Do not change the host's floating-point mode or pre-flush input or gain.
pub(crate) fn output_f32(x: f32) -> f32 {
    if x.is_subnormal() {
        0.0_f32.copysign(x)
    } else {
        x
    }
}

pub(crate) fn output_f64(x: f64) -> f64 {
    if x.is_subnormal() {
        0.0_f64.copysign(x)
    } else {
        x
    }
}

impl GainProcessor {
    fn apply<S: Copy + std::ops::Mul<Output = S>>(
        &self,
        block: &mut ProcessBlock<'_, S>,
        coefficient: impl Fn(f64) -> S,
        output: impl Fn(S) -> S,
    ) -> Result<(), ProcessError> {
        let mut gain = self.0.cursor(block)?;
        // No events means the effective value holds throughout this block.
        if block.frame_count() != 0 && block.parameter_events().is_empty() {
            let amount = coefficient(gain.value_at(0)?);
            return block
                .try_map_stereo(|_, frame| Ok(frame.map(|sample| output(sample * amount))));
        }
        block.try_map_stereo(|offset, frame| {
            let amount = coefficient(gain.value_at(offset)?);
            Ok(frame.map(|sample| output(sample * amount)))
        })
    }
}

impl Process<f32> for GainProcessor {
    fn process(&mut self, block: &mut ProcessBlock<'_, f32>) -> Result<(), ProcessError> {
        // Gain is bounded to [0, 1]; round before multiplying.
        #[allow(clippy::cast_possible_truncation)]
        self.apply(block, |value| value as f32, output_f32)
    }
}

impl Process<f64> for GainProcessor {
    fn process(&mut self, block: &mut ProcessBlock<'_, f64>) -> Result<(), ProcessError> {
        self.apply(block, std::convert::identity, output_f64)
    }
}
