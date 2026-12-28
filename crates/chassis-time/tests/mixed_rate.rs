//! Caller-owned placement of labelled frames and gain steps, not PCM conversion.

use chassis_time::{Rounding, TimeBase};
use std::ops::Range;

struct Placement {
    source: TimeBase,
    project: TimeBase,
    trim: i64,
    start: i64,
}

impl Placement {
    fn new(source_hz: u32, project_hz: u32) -> Self {
        Self {
            source: TimeBase::new(1, source_hz).unwrap(),
            project: TimeBase::new(1, project_hz).unwrap(),
            trim: 1001,
            start: 37,
        }
    }

    // The first retained source frame starts exactly at the placement. Keep
    // that origin pair even when delivering only a later part of the clip.
    fn boundary(&self, source_frame: i64) -> Option<i64> {
        let offset = source_frame.checked_sub(self.trim)?;
        let ticks = self.source.rescale(offset, self.project, Rounding::Ceil)?;
        self.start.checked_add(ticks)
    }
}

#[derive(Debug, Default, PartialEq)]
struct Trace {
    frames: Vec<(i64, u8)>, // project frame, effective gain in quarters
    edits: Vec<(i64, i64)>, // project frame, original source frame
}

// Each crop can run independently. Restore prior gain without redelivering
// those edits. A collapsed crop consumes no frames and owns no events.
fn deliver(placement: &Placement, steps: &[(i64, u8)], cuts: &[i64], block_size: i64) -> Trace {
    assert!(block_size > 0);
    let points: Vec<_> = steps
        .iter()
        .map(|&(source, gain)| (placement.boundary(source).unwrap(), source, gain))
        .collect();
    let mut trace = Trace::default();
    for pair in cuts.windows(2) {
        let mut start = placement.boundary(pair[0]).unwrap();
        let end = placement.boundary(pair[1]).unwrap();
        let (past, mut pending) = points.split_at(points.partition_point(|p| p.0 < start));
        let mut gain = past.last().map_or(4, |p| p.2);
        while start < end {
            let stop = start + block_size.min(end - start);
            let (block, rest) = pending.split_at(pending.partition_point(|p| p.0 < stop));
            pending = rest;
            let mut events = block.iter().peekable();
            for offset in 0..stop - start {
                while let Some(&(_, source, value)) = events.next_if(|p| p.0 - start == offset) {
                    trace.edits.push((start + offset, source));
                    gain = value;
                }
                trace.frames.push((start + offset, gain));
            }
            start = stop;
        }
    }
    trace
}

// Independent oracle: compare project and source tick starts by cross
// multiplication using the reduced ratio. No conversion or rounded cuts.
fn reference(crop: Range<i64>, steps: &[(i64, u8)], ratio: (i64, i64)) -> Trace {
    let (num, den) = ratio;
    let mut trace = Trace::default();
    let mut pending = steps.iter().peekable();
    let mut gain = 4;
    let mut tick = 0;
    while tick * den < (crop.end - 1001) * num {
        let selected = tick * den >= (crop.start - 1001) * num;
        while let Some(&(source, value)) = pending.next_if(|p| (p.0 - 1001) * num <= tick * den) {
            if selected {
                trace.edits.push((37 + tick, source));
            }
            gain = value;
        }
        if selected {
            trace.frames.push((37 + tick, gain));
        }
        tick += 1;
    }
    trace
}

fn compare(placement: &Placement, steps: &[(i64, u8)], cuts: &[i64], ratio: (i64, i64)) -> Trace {
    let end = *cuts.last().unwrap();
    let expected = reference(placement.trim..end, steps, ratio);
    for size in [1, 7, 64, 512] {
        assert_eq!(
            deliver(placement, steps, &[placement.trim, end], size),
            expected
        );
        assert_eq!(deliver(placement, steps, cuts, size), expected);
        // Concatenation alone would not detect a shared boundary shifted
        // equally on both sides. Check each crop's ownership separately.
        for pair in cuts.windows(2) {
            assert_eq!(
                deliver(placement, steps, pair, size),
                reference(pair[0]..pair[1], steps, ratio)
            );
        }
    }
    expected
}

#[test]
fn fractional_cuts_and_shared_boundary_edits_do_not_rebase_the_clip() {
    let clip = Placement::new(44_100, 48_000);
    let steps = [(1002, 2), (1065, 1), (1148, 3), (1294, 0), (1295, 4)];
    let cuts = [1001, 1002, 1003, 1065, 1148, 1150, 1295];
    let trace = compare(&clip, &steps, &cuts, (160, 147));
    assert_eq!(trace.frames.len(), 320);
    // Offset 64 falls between ticks; 147 is exactly tick 160. The step at
    // the exclusive clip end has no target frame in this export.
    assert_eq!(
        trace.edits,
        [(39, 1002), (107, 1065), (197, 1148), (356, 1294)]
    );
}

#[test]
fn collapsed_interval_defers_edits_to_the_next_project_frame_in_order() {
    let clip = Placement::new(48_000, 44_100);
    let steps = [(1013, 2), (1014, 1), (1015, 3), (1160, 0)];
    let cuts = [1001, 1013, 1014, 1015, 1160, 1161];
    assert_eq!(clip.boundary(1013), clip.boundary(1014));
    let trace = compare(&clip, &steps, &cuts, (147, 160));
    assert_eq!(trace.frames.len(), 147);
    assert_eq!(trace.edits, [(49, 1013), (49, 1014), (50, 1015)]);
    assert_eq!(trace.frames[12], (49, 1));
}

#[test]
fn long_block_sequence_exposes_accumulated_rounding() {
    let clip = Placement::new(44_100, 48_000);
    let blocks = 147 * 4096;
    let mut previous = clip.start;
    for index in 1..=blocks {
        let source = index * 64;
        let next = clip.boundary(clip.trim + source).unwrap();
        let tick = next - clip.start;
        assert!((tick - 1) * 147 < source * 160 && source * 160 <= tick * 147);
        assert!(matches!(next - previous, 69 | 70));
        previous = next;
    }
    let exact = previous - clip.start;
    let rounded_length = clip.boundary(clip.trim + 64).unwrap() - clip.start;
    assert_eq!(exact, 41_943_040);
    assert_eq!(blocks * rounded_length - exact, 204_800);
}

#[test]
fn reject_unrepresentable_origin_arithmetic() {
    let mut clip = Placement::new(44_100, 48_000);
    assert_eq!(clip.boundary(i64::MIN), None);
    assert_eq!(clip.boundary(i64::MAX), None);
    clip.start = i64::MAX;
    assert_eq!(clip.boundary(clip.trim), Some(i64::MAX));
    assert_eq!(clip.boundary(clip.trim + 1), None);
}
