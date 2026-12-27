//! Per-frame control for the walkthrough's held-gain comparison.
use super::super::{GAIN, Gain};
use chassis_runtime::{
    parameters::{FloatParameter, ParameterStore, ParameterStoreError},
    process::{ActivationConfig, ProcessBlock},
    runtime::{Component, Process, ProcessError, Processor},
    schema::{ComponentSchema, ComponentSchemaError},
    state::StateEntry,
};

pub(super) struct PerFrame;
pub(super) struct PerFrameProcessor(FloatParameter);

impl Component for PerFrame {
    type Processor = PerFrameProcessor;
    type ActivationError = ParameterStoreError;

    fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
        Gain.schema()
    }

    fn activate(
        &self,
        _: &ActivationConfig<'_>,
        parameters: &ParameterStore,
        _: &[StateEntry],
    ) -> Result<PerFrameProcessor, ParameterStoreError> {
        Ok(PerFrameProcessor(GAIN.resolve(parameters)?))
    }
}

impl Processor for PerFrameProcessor {}

impl Process<f64> for PerFrameProcessor {
    fn process(&mut self, block: &mut ProcessBlock<'_, f64>) -> Result<(), ProcessError> {
        let mut gain = self.0.cursor(block)?;
        block.try_map_stereo(|offset, frame| {
            let amount = gain.value_at(offset)?;
            Ok(frame.map(|sample| super::super::gain::output_f64(sample * amount)))
        })
    }
}

#[cfg(test)]
impl Process<f32> for PerFrameProcessor {
    fn process(&mut self, block: &mut ProcessBlock<'_, f32>) -> Result<(), ProcessError> {
        let mut gain = self.0.cursor(block)?;
        block.try_map_stereo(|offset, frame| {
            #[allow(clippy::cast_possible_truncation)]
            let amount = gain.value_at(offset)? as f32;
            Ok(frame.map(|sample| super::super::gain::output_f32(sample * amount)))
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

    macro_rules! output_boundary {
        ($name:ident, $sample:ty) => {
            #[test]
            fn $name() {
                let min = <$sample>::MIN_POSITIVE;
                let just_below = min.next_down() * 2.;
                assert!(just_below.is_normal());
                assert!((just_below * 0.5).is_subnormal());
                let mut path = managed(Gain);
                let mut reference = managed(PerFrame);
                let step = [ParameterEvent::set(
                    0,
                    path.gain_index,
                    ParameterEventValue::Float(0.5),
                )];
                // First use the timed step, then its completed value with no events.
                for events in [step.as_slice(), &[]] {
                    let ctx = ProcessContext::new(
                        Realtime,
                        &TransportSnapshot::UNKNOWN,
                        ParameterEvents::new(events, 5, 1).unwrap(),
                    );
                    let input = [0., min, just_below, 2. * min, 1.];
                    let mut audio = [input, input.map(|x| -x)];
                    let mut control = audio;
                    let probe = HeapProbe::start();
                    path.stage.process_stereo_in_place(ctx, &mut audio).unwrap();
                    reference
                        .stage
                        .process_stereo_in_place(ctx, &mut control)
                        .unwrap();
                    probe.assert_empty();
                    let expected = [0., 0., 0., min, 0.5];
                    for result in [audio, control] {
                        assert_eq!(
                            result[0].map(<$sample>::to_bits),
                            expected.map(<$sample>::to_bits)
                        );
                        assert_eq!(
                            result[1].map(<$sample>::to_bits),
                            expected.map(|x| (-x).to_bits())
                        );
                    }
                }
                // A tiny coefficient can still produce normal output. Only
                // the product, not the gain or input, is subject to cleanup.
                let tiny: f64 = (min * 0.5).into();
                let event = [ParameterEvent::set(
                    0,
                    path.gain_index,
                    ParameterEventValue::Float(tiny),
                )];
                let ctx = ProcessContext::new(
                    Realtime,
                    &TransportSnapshot::UNKNOWN,
                    ParameterEvents::new(&event, 1, 1).unwrap(),
                );
                let mut audio: [[$sample; 1]; 2] = [[2.], [-2.]];
                path.stage.process_stereo_in_place(ctx, &mut audio).unwrap();
                assert_eq!(
                    audio.map(|lane| lane[0].to_bits()),
                    [min.to_bits(), (-min).to_bits()]
                );
                path.stage.deactivate().unwrap();
                reference.stage.deactivate().unwrap();
            }
        };
    }
    output_boundary!(f32_output_boundary, f32);
    output_boundary!(f64_output_boundary, f64);

    // Exercise the managed stage directly: the surrounding path rejects zero
    // frames itself and would otherwise hide the processor's behavior.
    #[test]
    fn boundaries_ramps_and_held_values_match_walkthrough() {
        let gain = 0.333_333_33_f64;
        #[allow(clippy::cast_possible_truncation)]
        let rounded = 0.3_f32 * gain as f32;
        #[allow(clippy::cast_possible_truncation)]
        let late = (f64::from(0.3_f32) * gain) as f32;
        assert_ne!(rounded.to_bits(), late.to_bits());
        check(0.3_f32, -0.5_f32, gain, rounded);
        check(0.3_f64, -0.5_f64, gain, 0.3 * gain);
    }

    fn check<S: Copy + Into<f64>>(left: S, right: S, gain: f64, expected: S)
    where
        PerFrameProcessor: Process<S>,
        super::super::super::GainProcessor: Process<S>,
    {
        let mut baseline = managed(PerFrame);
        let mut candidate = managed(Gain);
        let index = baseline.gain_index;
        let set = |at, value| ParameterEvent::set(at, index, ParameterEventValue::Float(value));
        let ramp = [
            set(0, HELD),
            ParameterEvent::linear(2, index, 0.125),
            ParameterEvent::linear(4, index, HELD),
        ];
        let step = [set(4, gain)];
        let invalid = [set(1, 1.5)];
        let empty: &[ParameterEvent] = &[];
        for (frames, events, completed, reject) in [
            (0, empty, HELD, false),
            (1, empty, HELD, false),
            (5, &ramp[..], HELD, false),
            (5, &step[..], gain, false),
            (MAX, empty, gain, false),
            (5, &invalid[..], gain, true),
            (MAX + 1, empty, gain, true),
            (1, empty, gain, false),
        ] {
            let ctx = ProcessContext::new(
                Realtime,
                &TransportSnapshot::UNKNOWN,
                ParameterEvents::new(events, frames.try_into().unwrap(), 3).unwrap(),
            );
            let mut a = [[left; MAX + 1], [right; MAX + 1]];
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
            let bits = |x: S| x.into().to_bits();
            if reject {
                assert!(matches!(held, Err(InstanceProcessError::InvalidBlock(_))));
                assert_eq!(b[0].map(bits), [bits(left); MAX + 1]);
                assert_eq!(b[1].map(bits), [bits(right); MAX + 1]);
            } else {
                held.unwrap();
            }
            assert_eq!(a.map(|lane| lane.map(bits)), b.map(|lane| lane.map(bits)));
            if events.len() == 3 {
                assert_eq!(bits(b[1][2]), (-0.0625_f64).to_bits());
            }
            if frames == MAX {
                // 0.3 * 0.33333333 distinguishes f32 coefficient rounding
                // from multiplying in f64 and only then narrowing the result.
                assert_eq!(bits(b[0][0]), bits(expected));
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
