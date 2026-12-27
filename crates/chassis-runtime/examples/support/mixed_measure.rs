//! Run with `--measure` for execution costs or `--measure-held` for the paired gain trial.
#[path = "per_frame.rs"]
mod per_frame;
use super::{
    Gain, MAX, Path, compressor, context, prepare,
    steps::{CAPACITY, Step, take_before},
};
use chassis_dsp::dynamics::Compressor;
use chassis_runtime::{
    automation::{ParameterEvent, ParameterEventValue},
    process::ProcessMode::Realtime,
    runtime::{Component, Process},
};
use per_frame::PerFrame;
use std::{hint::black_box, time::Instant};

const FRAMES: usize = 65_536;
const ROUNDS: usize = 12;
const HELD: f64 = 0.625;

#[derive(Debug, Clone, Copy)]
enum Variant {
    Fused,
    Split,
    Manual,
    Routed,
    PerFrame,
}

fn managed<C: Component>(definition: C) -> Path<C::Processor>
where
    C::ActivationError: std::fmt::Debug,
{
    let mut path = prepare(definition);
    path.stage
        .parameters_mut()
        .set_event_value(path.gain_index, ParameterEventValue::Float(black_box(HELD)))
        .unwrap();
    path
}

// A caller that knows there is at most one point need not provision the
// general router. The stage still admits and validates its ordinary events.
fn manual<P: Process<f64>>(
    path: &mut Path<P>,
    start: usize,
    edits: &[Point],
    l: &mut [f64],
    r: &mut [f64],
) {
    let (threshold, event) = match edits {
        [] => (None, None),
        &[(frame, Step::Threshold(db))] => (Some((frame - start, db)), None),
        &[(frame, Step::Gain(value))] => (
            None,
            Some(ParameterEvent::set(
                (frame - start).try_into().unwrap(),
                path.gain_index,
                ParameterEventValue::Float(value),
            )),
        ),
        _ => unreachable!("only empty or sparse blocks"),
    };
    path.process(
        l,
        r,
        threshold.as_slice(),
        context(Realtime, l.len(), event.as_slice()),
    )
    .unwrap();
}
type Audio = [Vec<f64>; 2];
type Point = (usize, Step);

#[derive(Clone, Copy, Debug)]
enum Load {
    Empty,
    Sparse,
    Full,
}

struct Case {
    block: usize,
    load: Load,
    edits: Vec<Point>,
    dry: Audio,
    expected: Audio,
}

// Direct caller: stage the scalar state and both output lanes before publishing.
struct Direct {
    detector: Compressor,
    gain: f64,
    scratch: [[f64; MAX]; 2],
}

impl Direct {
    fn new() -> Self {
        Self {
            detector: compressor(),
            gain: black_box(HELD),
            scratch: [[0.; MAX]; 2],
        }
    }

    fn process<const SPLIT: bool>(
        &mut self,
        start: usize,
        mut edits: &[Point],
        left: &mut [f64],
        right: &mut [f64],
    ) {
        let n = left.len();
        assert!(n > 0 && n <= MAX && n == right.len() && edits.len() <= CAPACITY);
        let mut detector = self.detector.clone();
        let mut gain = self.gain;
        // Split is used only for zero or one step per block.
        let mut change_at = 0;
        if SPLIT {
            assert!(edits.len() <= 1);
        }
        let [l, r] = &mut self.scratch;
        for i in 0..n {
            while let Some(&(frame, step)) = edits.first() {
                if frame != start + i {
                    break;
                }
                match step {
                    Step::Threshold(db) => detector.set_threshold_db(db).unwrap(),
                    Step::Gain(value) => {
                        assert!((0.0..=1.0).contains(&value));
                        gain = value;
                        change_at = i;
                    }
                }
                edits = &edits[1..];
            }
            let wet = detector.process_stereo([left[i], right[i]]);
            [l[i], r[i]] = if SPLIT { wet } else { wet.map(|v| v * gain) };
        }
        assert!(edits.is_empty());
        if SPLIT {
            for lane in [&mut l[..n], &mut r[..n]] {
                let (before, after) = lane.split_at_mut(change_at);
                for v in before {
                    *v *= self.gain;
                }
                for v in after {
                    *v *= gain;
                }
            }
        }
        self.detector = detector;
        self.gain = gain;
        left.copy_from_slice(&l[..n]);
        right.copy_from_slice(&r[..n]);
    }
}

impl Case {
    fn new(block: usize, load: Load) -> Self {
        let mut edits = Vec::new();
        for start in (0..FRAMES).step_by(block) {
            let count = match load {
                Load::Empty => 0,
                Load::Sparse => usize::from(start % 256 == 0),
                Load::Full => CAPACITY,
            };
            for j in 0..count {
                let step = match edits.len() % 4 {
                    0 => Step::Threshold(-32.),
                    1 => Step::Gain(0.375),
                    2 => Step::Threshold(-14.),
                    _ => Step::Gain(0.875),
                };
                let offset = if count == 1 {
                    4
                } else {
                    j * (block - 1) / (count - 1)
                };
                edits.push((start + offset, step));
            }
        }
        let mut seed = 7_u32;
        let dry = std::array::from_fn(|_| {
            (0..FRAMES)
                .map(|i| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let scale = if i % 512 < 384 { 1. } else { 0.01 };
                    (f64::from(seed) / f64::from(u32::MAX) * 2. - 1.) * scale
                })
                .collect()
        });
        Self {
            block,
            load,
            edits,
            dry,
            expected: [vec![], vec![]],
        }
    }

    fn variants(&self) -> &'static [Variant] {
        use Variant::{Fused, Manual, Routed, Split};
        match self.load {
            Load::Empty | Load::Sparse => &[Fused, Split, Manual, Routed],
            Load::Full => &[Fused, Routed],
        }
    }

    fn preflight<P: Process<f64>>(&mut self, variant: Variant, mut path: Path<P>) {
        let mut direct = Direct::new();
        let mut split = Direct::new();
        let mut pending = self.edits.as_slice();
        let [mut left, mut right] = self.dry.clone();
        for start in (0..FRAMES).step_by(self.block) {
            let end = start + self.block;
            let edits = take_before(&mut pending, end);
            let l = &mut left[start..end];
            let r = &mut right[start..end];
            let mut a = [0.; MAX];
            let mut b = [0.; MAX];
            a[..self.block].copy_from_slice(l);
            b[..self.block].copy_from_slice(r);
            direct.process::<false>(start, edits, &mut a[..self.block], &mut b[..self.block]);
            let (mut actual, held) = match variant {
                Variant::Split => {
                    split.process::<true>(start, edits, l, r);
                    (
                        split.detector.clone(),
                        Some(ParameterEventValue::Float(split.gain)),
                    )
                }
                Variant::Manual | Variant::Routed | Variant::PerFrame => {
                    if matches!(variant, Variant::Manual) {
                        manual(&mut path, start, edits, l, r);
                    } else {
                        path.routed(Realtime, start, edits, l, r).unwrap();
                    }
                    (
                        path.compressor.clone(),
                        path.stage.parameters().get_event_value(path.gain_index),
                    )
                }
                Variant::Fused => unreachable!("fused is the reference"),
            };
            for i in 0..self.block {
                assert_eq!(
                    [l[i], r[i]].map(f64::to_bits),
                    [a[i], b[i]].map(f64::to_bits)
                );
            }
            assert_eq!(held, Some(ParameterEventValue::Float(direct.gain)));
            let mut expected = direct.detector.clone();
            // Quiet continuation exposes history. A fresh peak after reset
            // distinguishes held thresholds even when release masks a change.
            assert_eq!(
                actual.process_sample(0.001).to_bits(),
                expected.process_sample(0.001).to_bits()
            );
            actual.reset();
            expected.reset();
            assert_eq!(
                actual.process_sample(1.).to_bits(),
                expected.process_sample(1.).to_bits()
            );
        }
        assert!(pending.is_empty());
        path.stage.deactivate().unwrap();
        self.expected = [left, right];
    }

    fn pass<const CLOCK: bool>(
        &self,
        stats: &mut Stats,
        mut process: impl FnMut(usize, &[Point], &mut [f64], &mut [f64]),
    ) {
        let [mut left, mut right] = self.dry.clone();
        let mut pending = black_box(self.edits.as_slice());
        let begin = Instant::now();
        for (i, (l, r)) in left
            .chunks_exact_mut(self.block)
            .zip(right.chunks_exact_mut(self.block))
            .enumerate()
        {
            let start = i * self.block;
            let edits = take_before(&mut pending, start + self.block);
            let clock = CLOCK.then(Instant::now);
            process(start, black_box(edits), black_box(l), black_box(r));
            if let Some(t) = clock {
                stats.calls.push(t.elapsed().as_nanos());
            }
        }
        if !CLOCK {
            stats.batches.push(begin.elapsed().as_nanos());
        }
        for (actual, expected) in [left, right].iter().zip(&self.expected) {
            assert!(
                actual
                    .iter()
                    .zip(expected)
                    .all(|(a, b)| a.to_bits() == b.to_bits())
            );
        }
    }

    fn routed_pass<const CLOCK: bool, P: Process<f64>>(
        &self,
        mut path: Path<P>,
        stats: &mut Stats,
    ) {
        self.pass::<CLOCK>(stats, |start, edits, l, r| {
            path.routed(Realtime, start, edits, l, r).unwrap();
        });
        black_box(&path);
        path.stage.deactivate().unwrap();
    }

    fn measure<const CLOCK: bool>(&self, variant: Variant, stats: &mut Stats) {
        match variant {
            Variant::Fused | Variant::Split => {
                let mut direct = Direct::new();
                if matches!(variant, Variant::Fused) {
                    self.pass::<CLOCK>(stats, |start, edits, l, r| {
                        direct.process::<false>(start, edits, l, r);
                    });
                } else {
                    self.pass::<CLOCK>(stats, |start, edits, l, r| {
                        direct.process::<true>(start, edits, l, r);
                    });
                }
                black_box(&direct);
            }
            Variant::PerFrame => self.routed_pass::<CLOCK, _>(managed(PerFrame), stats),
            Variant::Routed => self.routed_pass::<CLOCK, _>(managed(Gain), stats),
            Variant::Manual => {
                let mut path = managed(Gain);
                self.pass::<CLOCK>(stats, |start, edits, l, r| {
                    manual(&mut path, start, edits, l, r);
                });
                black_box(&path);
                path.stage.deactivate().unwrap();
            }
        }
    }
}

#[derive(Default)]
struct Stats {
    batches: Vec<u128>,
    calls: Vec<u128>,
}

fn summary(ns: &mut [u128]) -> [u128; 4] {
    ns.sort_unstable();
    [
        ns[0],
        ns[ns.len() / 2 - 1].midpoint(ns[ns.len() / 2]),
        ns[(99 * ns.len()).div_ceil(100) - 1],
        ns[ns.len() - 1],
    ]
}

fn verified() -> Vec<Case> {
    let mut cases = Vec::new();
    for block in [8, 32, MAX] {
        for load in [Load::Empty, Load::Sparse, Load::Full] {
            let mut case = Case::new(block, load);
            for &variant in &case.variants()[1..] {
                case.preflight(variant, managed(Gain));
            }
            case.preflight(Variant::PerFrame, managed(PerFrame));
            cases.push(case);
        }
    }
    cases
}

#[test]
fn mixed_preflights() {
    assert_eq!(verified().len(), 9);
}

pub(super) fn run(held: bool) {
    let cases = verified();
    println!(
        "{} cases verified; frames={FRAMES} rounds={ROUNDS}",
        cases.len()
    );
    let mut clock: Vec<_> = (0..10_000)
        .map(|_| Instant::now().elapsed().as_nanos())
        .collect();
    println!("clock min/median/p99/max ns {:?}", summary(&mut clock));
    println!(
        "block load variant batch_min_ns batch_median_ns batch_max_ns call_median_ns call_p99_ns call_max_ns"
    );
    for case in cases {
        let variants = if held {
            &[Variant::PerFrame, Variant::Routed][..]
        } else {
            case.variants()
        };
        let mut stats: Vec<_> = variants
            .iter()
            .map(|_| Stats {
                calls: Vec::with_capacity(ROUNDS * FRAMES / case.block),
                batches: Vec::with_capacity(ROUNDS),
            })
            .collect();
        // Balanced orders: every variant occupies each position equally and
        // every directed pair occurs equally often as consecutive batches.
        let orders: &[&[usize]] = if variants.len() == 4 {
            &[&[0, 1, 3, 2], &[1, 2, 0, 3], &[2, 3, 1, 0], &[3, 0, 2, 1]]
        } else {
            &[&[0, 1], &[1, 0]]
        };
        for round in 0..ROUNDS {
            let order = orders[round % orders.len()];
            for &i in order {
                case.measure::<false>(variants[i], &mut stats[i]);
            }
            for &i in order.iter().rev() {
                case.measure::<true>(variants[i], &mut stats[i]);
            }
        }
        for (variant, mut s) in variants.iter().zip(stats) {
            println!(
                "rounds_ns {} {:?} {variant:?} {:?}",
                case.block, case.load, s.batches
            );
            let [min, median, _, max] = summary(&mut s.batches);
            let [_, call, p99, worst] = summary(&mut s.calls);
            println!(
                "{} {:?} {variant:?} {min} {median} {max} {call} {p99} {worst}",
                case.block, case.load
            );
        }
    }
}
