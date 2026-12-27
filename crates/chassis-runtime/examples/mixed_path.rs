//! Caller-owned linked compression with managed gain or a delayed parallel mix.
//! Prepare and retire the whole path outside processing, including on failure.
#[path = "support/delayed_mix.rs"]
mod delayed_mix;
#[path = "../../../examples/stereo-gain/gain.rs"]
mod gain;
#[cfg(test)]
#[path = "../../test-support/heap.rs"]
mod heap;
#[path = "support/mixed_measure.rs"]
mod measure;
#[path = "support/mixed_steps.rs"]
mod steps;
#[path = "support/stereo.rs"]
mod stereo;

use chassis_dsp::dynamics::{Compressor, CompressorError};
use chassis_runtime::{
    audio::DEFAULT_EFFECT_CONFIGURATION,
    automation::{ParameterEvent, ParameterEventValue},
    composition::StereoCompensation,
    process::{ProcessConfig, ProcessContext, ProcessMode},
    runtime::{
        BoundComponent, Component, InstanceLifecycleError, InstanceProcessError, InstanceRuntime,
        LatencySamples, Process, Processor, TailLength,
    },
};
use gain::{GAIN, Gain, GainProcessor};
use std::num::NonZeroU32;

const MAX: usize = 64;
const RATE: f64 = 48_000.;
const EDIT: usize = 41;
const TRIM: usize = 53;
const LENGTH: usize = 117;

fn compressor() -> Compressor {
    Compressor::new(RATE, -20., 2., 0., 10.).unwrap()
}

struct Path<P: Processor> {
    compressor: Compressor,
    stage: InstanceRuntime<P>,
    gain_index: chassis_runtime::parameters::ParameterIndex,
    dry: Option<StereoCompensation<f64>>,
    scratch: [[f64; MAX]; 2],
    failed: bool,
}

#[derive(Debug, PartialEq)]
enum Failure {
    Shape,
    Capacity,
    Timing,
    GainValue,
    Threshold(CompressorError),
    Stage(InstanceProcessError),
    Reset(InstanceLifecycleError),
    Failed,
}

fn config() -> ProcessConfig {
    ProcessConfig::new(
        RATE,
        None,
        NonZeroU32::new(MAX.try_into().unwrap()).unwrap(),
        steps::CAPACITY.try_into().unwrap(),
    )
    .unwrap()
}

fn prepare<C: Component>(definition: C) -> Path<C::Processor>
where
    C::ActivationError: std::fmt::Debug,
{
    let component = BoundComponent::new(definition).unwrap();
    let mut stage = component.instantiate();
    stage
        .activate(&component, config(), DEFAULT_EFFECT_CONFIGURATION)
        .unwrap();
    Path {
        compressor: compressor(),
        gain_index: GAIN.resolve(stage.parameters()).unwrap().index(),
        stage,
        dry: None,
        scratch: [[0.; MAX]; 2],
        failed: false,
    }
}

impl<P: Process<f64>> Path<P> {
    // Both destinations use offsets from the same block start.
    fn process(
        &mut self,
        left: &mut [f64],
        right: &mut [f64],
        mut thresholds: &[(usize, f64)],
        context: ProcessContext<'_>,
    ) -> Result<(), Failure> {
        if self.failed {
            return Err(Failure::Failed);
        }
        let n = left.len();
        if n == 0
            || n > MAX
            || n != right.len()
            || n != context.parameter_events().frame_count() as usize
        {
            return Err(Failure::Shape);
        }
        if thresholds.len() > steps::CAPACITY {
            return Err(Failure::Capacity);
        }
        // Stage the small scalar detector too: even a late invalid threshold
        // can be corrected without replaying any part of this block.
        let mut detector = self.compressor.clone();
        let [l, r] = &mut self.scratch;
        for i in 0..n {
            while let Some(&(at, db)) = thresholds.first() {
                if at != i {
                    break;
                }
                detector.set_threshold_db(db).map_err(Failure::Threshold)?;
                thresholds = &thresholds[1..];
            }
            [l[i], r[i]] = detector.process_stereo([left[i], right[i]]);
        }
        if !thresholds.is_empty() {
            return Err(Failure::Timing);
        }

        // Once committed, even a stage admission error invalidates this path.
        self.failed = true;
        self.compressor = detector;
        self.stage
            .process_stereo_in_place(context, &mut [&mut l[..n], &mut r[..n]])
            .map_err(Failure::Stage)?;
        // Dry history advances only after the whole wet block succeeds.
        if let Some(dry) = &mut self.dry {
            for i in 0..n {
                let [dry_left, dry_right] = dry.process_frame([left[i], right[i]]);
                l[i] = l[i].midpoint(dry_left);
                r[i] = r[i].midpoint(dry_right);
            }
        }
        left.copy_from_slice(&l[..n]);
        right.copy_from_slice(&r[..n]);
        self.failed = false;
        Ok(())
    }

    fn reset(&mut self) -> Result<(), Failure> {
        if self.failed {
            return Err(Failure::Failed);
        }
        self.failed = true;
        self.compressor.reset();
        if let Some(dry) = &mut self.dry {
            dry.reset();
        }
        self.stage.reset().map_err(Failure::Reset)?;
        self.failed = false;
        Ok(())
    }
}

fn context(mode: ProcessMode, n: usize, events: &[ParameterEvent]) -> ProcessContext<'_> {
    stereo::context(mode, n.try_into().unwrap(), events)
}

fn input(i: usize) -> [f64; 2] {
    match i {
        0 => [0.05, -1.],
        89 => [-0.8, 0.02],
        _ => [0.01, -0.005],
    }
}

fn verify(mut path: Path<GainProcessor>, mode: ProcessMode, block: usize) {
    let index = path.gain_index;
    let mut direct = compressor();
    let mut start = 0;
    while start < LENGTH {
        let limit = if start < EDIT { EDIT } else { LENGTH };
        let end = (start + block).min(limit);
        let event = (start..end).contains(&TRIM).then(|| {
            ParameterEvent::set(
                (TRIM - start).try_into().unwrap(),
                index,
                ParameterEventValue::Float(0.5),
            )
        });
        let mut left = [0.; MAX];
        let mut right = [0.; MAX];
        let n = end - start;
        for i in 0..n {
            [left[i], right[i]] = input(start + i);
        }
        #[cfg(test)]
        let probe = heap::HeapProbe::start();
        path.process(
            &mut left[..n],
            &mut right[..n],
            if start == EDIT { &[(0, -46.)] } else { &[] },
            context(mode, n, event.as_slice()),
        )
        .unwrap();
        #[cfg(test)]
        probe.assert_empty();
        for i in start..end {
            if i == EDIT {
                direct.set_threshold_db(-46.).unwrap();
            }
            let gain = if i < TRIM { 1. } else { 0.5 };
            let expected = direct
                .process_stereo(input(i))
                .map(|s| (s * gain).to_bits());
            assert_eq!(
                [left[i - start], right[i - start]].map(f64::to_bits),
                expected,
                "frame {i}"
            );
        }
        assert_eq!(path.stage.active_latency(), Some(LatencySamples::new(0)));
        assert_eq!(path.stage.active_tail(), Some(TailLength::ZERO));
        assert!(!path.stage.restart_requested());
        start = end;
    }
    assert_eq!(
        path.stage.parameters().get_event_value(index),
        Some(ParameterEventValue::Float(0.5))
    );
    // Reset drops the release history, not the accepted threshold or gain.
    let mut l = [0.01];
    let mut r = [-0.005];
    #[cfg(test)]
    let probe = heap::HeapProbe::start();
    path.reset().unwrap();
    path.process(&mut l, &mut r, &[], context(mode, 1, &[]))
        .unwrap();
    #[cfg(test)]
    probe.assert_empty();
    direct.reset();
    assert_eq!(
        [l[0], r[0]].map(f64::to_bits),
        direct.process_stereo(input(1)).map(|v| (v * 0.5).to_bits())
    );
    path.stage.deactivate().unwrap();
}

fn main() {
    let held = std::env::args().any(|arg| arg == "--measure-held");
    if held || std::env::args().any(|arg| arg == "--measure") {
        measure::run(held);
        return;
    }
    verify(prepare(Gain), ProcessMode::Offline, MAX);
    verify(prepare(Gain), ProcessMode::Realtime, 17);
    delayed_mix::verify(ProcessMode::Offline, MAX, stereo::Delay::pure(3));
    delayed_mix::verify(
        ProcessMode::Realtime,
        17,
        stereo::Delay {
            latency: 5,
            echo_after: 3,
        },
    );
    steps::verify(ProcessMode::Realtime, MAX);
    println!("Serial gain, delayed mixes and ordered edits match direct processing.");
}

#[cfg(test)]
mod tests {
    use super::*;
    use ProcessMode::Realtime;
    use chassis_runtime::{
        parameters::ParameterStore,
        process::{ActivationConfig, ProcessBlock},
        runtime::ProcessError,
        schema::{ComponentSchema, ComponentSchemaError},
        state::StateEntry,
    };
    use heap::HeapProbe;

    #[test]
    fn schedules_match_direct_frames() {
        main();
        for block in [1, 12, 31] {
            verify(prepare(Gain), Realtime, block);
        }
    }

    #[test]
    fn preflight_is_retryable() {
        let mut path = prepare(Gain);
        let mut l = [1.; MAX + 1];
        let mut r = [-0.5; MAX + 1];
        let probe = HeapProbe::start();
        for (a, b, n) in [(1, 2, 1), (1, 1, 2), (MAX + 1, MAX + 1, MAX + 1), (0, 0, 0)] {
            assert_eq!(
                path.process(
                    &mut l[..a],
                    &mut r[..b],
                    &[(0, -90.)],
                    context(Realtime, n, &[])
                ),
                Err(Failure::Shape)
            );
        }
        assert_eq!(
            path.process(
                &mut l[..1],
                &mut r[..1],
                &[(0, f64::NAN)],
                context(Realtime, 1, &[])
            ),
            Err(Failure::Threshold(CompressorError::Threshold))
        );
        probe.assert_empty();
        assert_eq!(l.map(f64::to_bits), [1_f64.to_bits(); MAX + 1]);
        assert_eq!(r.map(f64::to_bits), [(-0.5_f64).to_bits(); MAX + 1]);
        // Quiet input exposes any unexpected release or threshold change.
        let mut left = [0.01];
        path.process(&mut left, &mut [0.], &[], context(Realtime, 1, &[]))
            .unwrap();
        assert_eq!(left[0].to_bits(), 0.01_f64.to_bits());
        verify(path, Realtime, MAX);
    }

    struct Broken;
    impl Component for Broken {
        type Processor = Self;
        type ActivationError = std::convert::Infallible;
        fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
            Gain.schema()
        }
        fn activate(
            &self,
            _: &ActivationConfig<'_>,
            _: &ParameterStore,
            _: &[StateEntry],
        ) -> Result<Self, Self::ActivationError> {
            Ok(Self)
        }
    }
    impl Processor for Broken {}
    impl Process<f64> for Broken {
        fn process(&mut self, block: &mut ProcessBlock<'_, f64>) -> Result<(), ProcessError> {
            assert!(HeapProbe::active());
            block.try_map_stereo::<ProcessError>(|_, _| Ok([0.; 2]))?;
            Err(ProcessError::Message("after writing"))
        }
    }

    fn fail<P: Process<f64>>(
        mut path: Path<P>,
        frame: usize,
        events: &[ParameterEvent],
    ) -> InstanceProcessError {
        let [left, right] = input(frame);
        let mut l = [left];
        let mut r = [right];
        let before = path.compressor.clone().process_sample(0.01);
        let probe = HeapProbe::start();
        let Err(Failure::Stage(error)) =
            path.process(&mut l, &mut r, &[], context(Realtime, 1, events))
        else {
            panic!("expected downstream failure")
        };
        assert_ne!(
            path.compressor.clone().process_sample(0.01).to_bits(),
            before.to_bits()
        );
        assert_eq!(path.reset(), Err(Failure::Failed));
        assert_eq!(
            path.process(&mut l, &mut r, &[], context(Realtime, 1, &[])),
            Err(Failure::Failed)
        );
        probe.assert_empty();
        assert_eq!(
            [l[0], r[0]].map(f64::to_bits),
            input(frame).map(f64::to_bits)
        );
        path.stage.deactivate().unwrap();
        error
    }

    #[test]
    fn downstream_failure_requires_rebuild_and_replay() {
        let mut path = prepare(Gain);
        // Commit the first peak. Recovery must replay it before frame one.
        path.process(&mut [0.05], &mut [-1.], &[], context(Realtime, 1, &[]))
            .unwrap();
        let index = GAIN.resolve(path.stage.parameters()).unwrap().index();
        let bad = ParameterEvent::set(0, index, ParameterEventValue::Float(2.));
        assert!(matches!(
            fail(path, 1, &[bad]),
            InstanceProcessError::InvalidBlock(_)
        ));
        assert_eq!(
            fail(prepare(Broken), 0, &[]),
            InstanceProcessError::Processor(ProcessError::Message("after writing"))
        );
        verify(prepare(Gain), Realtime, 17);
    }
}
