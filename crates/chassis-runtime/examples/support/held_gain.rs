//! Benchmark-only f64 counterpart to the walkthrough gain.
use super::super::{GAIN, Gain};
use chassis_runtime::{
    parameters::{FloatParameter, ParameterStore, ParameterStoreError},
    process::{ActivationConfig, ProcessBlock},
    runtime::{Component, Process, ProcessError, Processor},
    schema::{ComponentSchema, ComponentSchemaError},
    state::StateEntry,
};

pub(super) struct HeldGain;
pub(super) struct HeldProcessor(FloatParameter);

impl Component for HeldGain {
    type Processor = HeldProcessor;
    type ActivationError = ParameterStoreError;

    fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
        Gain.schema()
    }

    fn activate(
        &self,
        _: &ActivationConfig<'_>,
        parameters: &ParameterStore,
        _: &[StateEntry],
    ) -> Result<HeldProcessor, ParameterStoreError> {
        Ok(HeldProcessor(GAIN.resolve(parameters)?))
    }
}

impl Processor for HeldProcessor {}

impl Process<f64> for HeldProcessor {
    fn process(&mut self, block: &mut ProcessBlock<'_, f64>) -> Result<(), ProcessError> {
        let mut gain = self.0.cursor(block)?;
        if block.frame_count() != 0 && block.parameter_events().is_empty() {
            let amount = gain.value_at(0)?;
            return block.try_map_stereo(|_, frame| Ok(frame.map(|sample| sample * amount)));
        }
        block.try_map_stereo(|offset, frame| {
            let amount = gain.value_at(offset)?;
            Ok(frame.map(|sample| sample * amount))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::heap::HeapProbe;
    use super::super::{HELD, MAX, managed};
    use super::*;
    use chassis_runtime::{
        automation::{ParameterEvent, ParameterEventValue, ParameterEvents},
        process::{ProcessContext, ProcessMode::Realtime},
        runtime::InstanceProcessError,
        transport::TransportSnapshot,
    };

    // Exercise the managed stage directly: the surrounding path rejects zero
    // frames itself and would otherwise hide the processor's behavior.
    #[test]
    fn boundaries_ramps_and_held_values_match_walkthrough() {
        let mut baseline = managed(Gain);
        let mut candidate = managed(HeldGain);
        let index = baseline.gain_index;
        let set = |at, value| ParameterEvent::set(at, index, ParameterEventValue::Float(value));
        let ramp = [
            set(0, HELD),
            ParameterEvent::linear(2, index, 0.125),
            ParameterEvent::linear(4, index, HELD),
        ];
        let step = [set(4, 0.25)];
        let invalid = [set(1, 1.5)];
        let empty: &[ParameterEvent] = &[];
        for (frames, events, completed, reject) in [
            (0, empty, HELD, false),
            (1, empty, HELD, false),
            (5, &ramp[..], HELD, false),
            (5, &step[..], 0.25, false),
            (MAX, empty, 0.25, false),
            (5, &invalid[..], 0.25, true),
            (MAX + 1, empty, 0.25, true),
            (1, empty, 0.25, false),
        ] {
            let ctx = ProcessContext::new(
                Realtime,
                &TransportSnapshot::UNKNOWN,
                ParameterEvents::new(events, frames.try_into().unwrap(), 3).unwrap(),
            );
            let mut a = [[1.; MAX + 1], [-0.5; MAX + 1]];
            let mut b = a;
            let [al, ar] = &mut a;
            let [bl, br] = &mut b;
            let probe = HeapProbe::start();
            let original = baseline
                .stage
                .process_stereo_in_place(ctx, &mut [&mut al[..frames], &mut ar[..frames]]);
            let held = candidate
                .stage
                .process_stereo_in_place(ctx, &mut [&mut bl[..frames], &mut br[..frames]]);
            probe.assert_empty();
            assert_eq!(original, held);
            if reject {
                assert!(matches!(held, Err(InstanceProcessError::InvalidBlock(_))));
            } else {
                held.unwrap();
            }
            assert_eq!(
                a.map(|lane| lane.map(f64::to_bits)),
                b.map(|lane| lane.map(f64::to_bits))
            );
            if events.len() == 3 {
                assert_eq!(b[0][2].to_bits(), 0.125_f64.to_bits());
            }
            let expected = Some(ParameterEventValue::Float(completed));
            assert_eq!(
                candidate.stage.parameters().get_event_value(index),
                expected
            );
            assert_eq!(baseline.stage.parameters().get_event_value(index), expected);
        }
        candidate.stage.deactivate().unwrap();
        baseline.stage.deactivate().unwrap();
    }
}
