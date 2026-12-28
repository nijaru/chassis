//! Bounded offline I/O fixtures. Each 16-frame period leaves room for both echoes.

#[path = "compressor_seek.rs"]
mod compressor_seek;
#[path = "staged_export.rs"]
mod staged_export;

use super::{A, A_AUDIO, B, B_AUDIO, Clip, Completion, EXPECTED, Failure, Scope, Summary, export};
use chassis_dsp::meter::{estimated_true_peak, sample_peak};
use std::{
    io::{self, Read, Seek, SeekFrom, Write},
    ops::Range,
};

const PERIOD: usize = 16;
const REPEATS: usize = 4096;
const EXTRA: usize = (REPEATS - 1) * PERIOD;
const FRAME: usize = 16; // Two little-endian f64 samples.

struct Fragments {
    period: [[[u8; 8]; 2]; PERIOD],
    position: usize,
    read_bytes: usize,
    chunk: usize,
    end: usize,
    error: Option<io::ErrorKind>,
}

impl Fragments {
    fn new(samples: &[[f64; 2]], chunk: usize, frames: usize) -> Self {
        let mut period = [[[0; 8]; 2]; PERIOD];
        for (dst, frame) in period.iter_mut().zip(samples) {
            *dst = frame.map(f64::to_le_bytes);
        }
        Self {
            period,
            position: 0,
            read_bytes: 0,
            chunk,
            end: frames * FRAME,
            error: None,
        }
    }
}

impl Seek for Fragments {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let SeekFrom::Start(offset) = from else {
            return Err(io::ErrorKind::Unsupported.into());
        };
        let position = usize::try_from(offset).map_err(|_| io::ErrorKind::InvalidInput)?;
        if position > self.end {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.position = position;
        Ok(offset)
    }
}

impl Read for Fragments {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        if self.position == self.end {
            return self.error.map_or(Ok(0), |kind| Err(kind.into()));
        }
        let bytes = self.period.as_flattened().as_flattened();
        let src = &bytes[self.position % bytes.len()..];
        let n = dst
            .len()
            .min(self.chunk)
            .min(self.end - self.position)
            .min(src.len());
        dst[..n].copy_from_slice(&src[..n]);
        self.position += n;
        self.read_bytes += n;
        Ok(n)
    }
}

pub(super) fn fixture(
    sink: &mut impl Write,
    partitions: &[u32],
    selection: Range<usize>,
    scope: Scope,
    cancel: impl FnMut() -> bool,
) -> Result<Summary, Failure> {
    let mut a = Fragments::new(&A_AUDIO, 3, A.frames);
    let mut b = Fragments::new(&B_AUDIO, 11, B.frames);
    let result = export(
        [(&A, &mut a), (&B, &mut b)],
        sink,
        partitions,
        selection,
        scope,
        cancel,
    );
    if let Ok(summary) = &result {
        let consumed = match summary.completion {
            Completion::Project(report) => report.consumed,
            Completion::Selection { consumed, .. } => consumed,
        };
        for (clip, input) in [(&A, a), (&B, b)] {
            let count = (clip.start..clip.end())
                .take_while(|&i| i < consumed)
                .count();
            assert_eq!(input.position, count * FRAME);
        }
    }
    result
}

fn reject_incomplete_input(expected: &[u8]) {
    for error in [None, Some(io::ErrorKind::InvalidData)] {
        let mut a = Fragments::new(&A_AUDIO, 1, A.frames);
        let mut b = Fragments::new(&B_AUDIO, 7, B.frames);
        b.end -= 3;
        b.error = error;
        let mut bytes = [0xff; 13 * FRAME];
        let mut sink = bytes.as_mut_slice();
        let Err(Failure::Input(reason)) = export(
            [(&A, &mut a), (&B, &mut b)],
            &mut sink,
            &[5, 5],
            0..13,
            Scope::Project { tail_limit: 32 },
            || false,
        ) else {
            panic!("expected input failure")
        };
        assert_eq!(reason.kind(), error.unwrap_or(io::ErrorKind::UnexpectedEof));
        // A has advanced through the failed block. Only the first block reached the sink.
        assert_eq!((a.position, b.position), (a.end, b.end));
        assert_eq!(sink.len(), 11 * FRAME);
        assert_eq!(&bytes[..2 * FRAME], &expected[..2 * FRAME]);
    }
}

fn check_read_boundary(expected: &[u8]) {
    // A requested end of 2 needs five input frames, including two from B.
    // An eight-frame request must not pull even one byte from B's third frame.
    for (scope, end) in [
        (Scope::Selection, 2),
        (Scope::Selection, 3),
        (Scope::Project { tail_limit: 6 }, 2),
    ] {
        let mut a = Fragments::new(&A_AUDIO, 3, A.frames);
        let mut b = Fragments::new(&B_AUDIO, 11, 2);
        b.error = Some(io::ErrorKind::InvalidData);
        let mut bytes = [0xff; FRAME];
        let result = export(
            [(&A, &mut a), (&B, &mut b)],
            &mut bytes.as_mut_slice(),
            &[8],
            1..end,
            scope,
            || false,
        );
        assert_eq!(b.position, 2 * FRAME);
        if matches!(scope, Scope::Selection) && end == 2 {
            assert_eq!(
                result.unwrap().completion,
                Completion::Selection {
                    consumed: 5,
                    drained: 0
                }
            );
            assert_eq!(a.position, 4 * FRAME);
            assert_eq!(bytes, expected[FRAME..2 * FRAME]);
        } else {
            let Err(Failure::Input(error)) = result else {
                panic!("expected a read failure")
            };
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
            assert_eq!(bytes, [0xff; FRAME]);
        }
    }
}

fn cancel_before_second_clip() {
    let mut a = Fragments::new(&A_AUDIO, 3, A.frames);
    let mut b = Fragments::new(&B_AUDIO, 11, B.frames);
    let mut calls = 0;
    let result = export(
        [(&A, &mut a), (&B, &mut b)],
        &mut io::sink(),
        &[0, 1, 2],
        0..13,
        Scope::Project { tail_limit: 32 },
        || {
            calls += 1;
            calls == 4
        },
    );
    let Err(Failure::Incomplete(report)) = result else {
        panic!("expected input cancellation");
    };
    assert_eq!(report.status, super::RenderStatus::Cancelled);
    assert_eq!((report.consumed, report.written), (3, 0));
    assert_eq!((a.position, b.position), (2 * FRAME, 0));
}

pub(super) fn check_seek(
    partitions: &[u32],
    selection: Range<usize>,
    replay: &Summary,
    expected: &[u8],
) {
    let mut bytes = [0xff; 13 * FRAME];
    let mut sink = bytes.as_mut_slice();
    let mut a = Fragments::new(&A_AUDIO, 3, A.frames);
    let mut b = Fragments::new(&B_AUDIO, 11, B.frames);
    let summary = super::seek_selection(
        [(&A, &mut a), (&B, &mut b)],
        &mut sink,
        partitions,
        selection.clone(),
        || false,
    )
    .unwrap();
    assert_eq!(sink.len(), (13 - selection.len()) * FRAME);
    assert_eq!(bytes, expected);
    assert_eq!(summary.frames, replay.frames);
    assert_eq!(summary.channels, replay.channels);
    let Completion::Selection { consumed, drained } = replay.completion else {
        panic!("expected selection");
    };
    let origin = if selection.is_empty() {
        0
    } else {
        selection.start.saturating_sub(7)
    };
    assert_eq!(
        summary.completion,
        Completion::Selection {
            consumed: consumed - origin,
            drained
        }
    );
    for (clip, reader) in [(&A, a), (&B, b)] {
        let frames = (clip.start..clip.end())
            .filter(|i| !selection.is_empty() && (origin..selection.end + 3).contains(i))
            .count();
        assert_eq!(reader.read_bytes, frames * FRAME);
    }
}

fn check_late_selection(first: &Clip, second: &Clip, extra: usize) {
    let mut a = Fragments::new(&A_AUDIO, 17, first.frames);
    let mut b = Fragments::new(&B_AUDIO, 29, second.frames);
    let mut replay = [0; 2 * FRAME];
    let range = extra + 11..extra + 13;
    let reference = export(
        [(first, &mut a), (second, &mut b)],
        &mut replay.as_mut_slice(),
        &[5, 0, 3],
        range.clone(),
        Scope::Selection,
        || false,
    )
    .unwrap();
    assert_eq!(
        reference.completion,
        Completion::Selection {
            consumed: extra + 10,
            drained: 6
        }
    );
    assert_eq!((a.read_bytes, b.read_bytes), (a.end, b.end));

    // Reposition the exhausted readers. Both clip-relative offsets are nonzero.
    let mut output = [0xff; 2 * FRAME];
    let result = super::seek_selection(
        [(first, &mut a), (second, &mut b)],
        &mut output.as_mut_slice(),
        &[2, 1, 0, 5],
        range,
        || false,
    )
    .unwrap();
    assert_eq!(
        result.completion,
        Completion::Selection {
            consumed: 6,
            drained: 6
        }
    );
    assert_eq!(
        (a.read_bytes - a.end, b.read_bytes - b.end),
        (2 * FRAME, 6 * FRAME)
    );
    assert_eq!(output, replay);
    assert_eq!(result.channels, reference.channels);
}

#[test]
fn malformed_gain_steps_fail_before_coalescing() {
    use super::GainSteps;
    for invalid in [
        [(2, 0.0), (1, 1.0)],
        [(1, f64::NAN), (1, 0.5)],
        [(1, -0.1), (1, 0.5)],
        [(1, 0.5), (1, 1.1)],
    ] {
        assert!(matches!(
            GainSteps::prepare(&invalid),
            Err(Failure::InvalidGain)
        ));
    }
}

fn automated_clips(extra: usize) -> (Clip, Clip) {
    use super::GainSteps;
    let first = Clip {
        frames: A.frames + extra,
        gain: GainSteps::prepare(&[
            (1, 0.0),
            (extra + 1, 0.75),
            (extra + 1, 0.5),
            (extra + 5, 0.25),
        ])
        .unwrap(),
        ..A
    };
    // Fill all eight event slots in the first sought block of [8,13).
    let second = Clip {
        frames: B.frames + extra,
        gain: GainSteps::prepare(&[
            (extra + 1, 0.0),
            (extra + 2, 1.0),
            (extra + 3, 0.5),
            (extra + 4, 0.0),
            (extra + 5, 0.75),
            (extra + 6, 1.0),
            (extra + 7, 1.0),
            (extra + 8, 0.25),
            (extra + 9, 0.5),
            (extra + 10, 0.0),
        ])
        .unwrap(),
        ..B
    };
    (first, second)
}

#[test]
fn held_gain_and_ordered_steps_survive_seek() {
    let extra = EXTRA;
    let (first, second) = automated_clips(extra);
    // A's echoes at 8,11,12 add (0.5,0), (0,0.25), (0.5,0.125).
    // B's direct left pair is 4,16 and its echoes are 2,8.
    let expected = [
        [4.5_f64, 0.25],
        [16., 0.25],
        [2., 0.],
        [8., 0.25],
        [0.5, 0.125],
    ]
    .map(|frame| frame.map(f64::to_le_bytes));
    for start in [8, 11] {
        let range = extra + start..extra + 13;
        let mut a = Fragments::new(&A_AUDIO, 17, first.frames);
        let mut b = Fragments::new(&B_AUDIO, 29, second.frames);
        let mut replay = [0; 5 * FRAME];
        let reference = export(
            [(&first, &mut a), (&second, &mut b)],
            &mut replay.as_mut_slice(),
            &[],
            range.clone(),
            Scope::Selection,
            || false,
        )
        .unwrap();
        assert_eq!(
            reference.completion,
            Completion::Selection {
                consumed: extra + 10,
                drained: 6
            }
        );
        assert_eq!((a.read_bytes, b.read_bytes), (a.end, b.end));
        assert_eq!(
            &replay[..range.len() * FRAME],
            expected[start - 8..].as_flattened().as_flattened()
        );
        for schedule in [&[0, 8, 8][..], &[1; 16], &[2, 0, 3, 5]] {
            let before = (a.read_bytes, b.read_bytes);
            let mut bytes = [0; 5 * FRAME];
            let result = super::seek_selection(
                [(&first, &mut a), (&second, &mut b)],
                &mut bytes.as_mut_slice(),
                schedule,
                range.clone(),
                || false,
            )
            .unwrap();
            // B's long stream includes two silent frames before the last pattern.
            let counts = if start == 8 { (5, 9) } else { (2, 6) };
            assert_eq!(
                (a.read_bytes - before.0, b.read_bytes - before.1),
                (counts.0 * FRAME, counts.1 * FRAME)
            );
            assert_eq!(
                result.completion,
                Completion::Selection {
                    consumed: 17 - start,
                    drained: 6
                }
            );
            assert_eq!(bytes, replay);
            assert_eq!(result.channels, reference.channels);
        }
    }
    // Same seven audio frames, but discard only A's pre-origin controls.
    let missing = Clip {
        gain: super::GainSteps::prepare(&[(extra + 5, 0.25)]).unwrap(),
        ..first
    };
    let mut a = Fragments::new(&A_AUDIO, 17, missing.frames);
    let mut b = Fragments::new(&B_AUDIO, 29, second.frames);
    let mut bytes = [0; 2 * FRAME];
    super::seek_selection(
        [(&missing, &mut a), (&second, &mut b)],
        &mut bytes.as_mut_slice(),
        &[],
        extra + 11..extra + 13,
        || false,
    )
    .unwrap();
    assert_eq!(bytes[8..16], 0.5_f64.to_le_bytes());
    assert_ne!(bytes[8..16], expected[3][1]);
}

#[test]
fn short_preroll_changes_audio_and_bad_seeks_fail() {
    // Starting at 2 rather than 1 loses A's first echo at frame 8.
    let mut a = Fragments::new(&A_AUDIO, 3, A.frames);
    let mut b = Fragments::new(&B_AUDIO, 11, B.frames);
    A.position(&mut a, 2).unwrap();
    B.position(&mut b, 2).unwrap();
    let mut bytes = [0; FRAME];
    super::render_from(
        super::Replay::Echoes(2),
        [(&A, &mut a), (&B, &mut b)],
        &mut bytes.as_mut_slice(),
        &[],
        8..9,
        Scope::Selection,
        || false,
    )
    .unwrap();
    assert_eq!(bytes[..8], 16f64.to_le_bytes());
    assert_ne!(bytes[..8], EXPECTED[0][8].to_le_bytes());

    let positions = (a.position, b.position);
    let invalid = super::seek_selection(
        [(&A, &mut a), (&B, &mut b)],
        &mut io::sink(),
        &[],
        11..14,
        || false,
    );
    assert!(matches!(invalid, Err(Failure::InvalidSelection)));
    assert_eq!((a.position, b.position), positions);

    // Selection 12..13 starts replay at 5, two frames into B.
    for (available, kind) in [
        (1, io::ErrorKind::InvalidInput),
        (3, io::ErrorKind::UnexpectedEof),
    ] {
        let mut b = Fragments::new(&B_AUDIO, 11, available);
        let mut sink = bytes.as_mut_slice();
        let Err(Failure::Input(error)) =
            super::seek_selection([(&A, &mut a), (&B, &mut b)], &mut sink, &[], 12..13, || {
                false
            })
        else {
            panic!("expected failed seek or read")
        };
        assert_eq!(error.kind(), kind);
        assert_eq!(sink.len(), FRAME);
    }
}

struct CheckBytes<'a> {
    expected: &'a [u8],
    position: usize,
}

impl Write for CheckBytes<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        for &byte in bytes {
            let offset = self.position % (PERIOD * FRAME);
            assert_eq!(byte, self.expected.get(offset).copied().unwrap_or(0));
            self.position += 1;
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn incomplete_reads_and_cancellation_preserve_prefixes() {
    let expected = super::expected_pcm();
    reject_incomplete_input(&expected);
    cancel_before_second_clip();
    check_read_boundary(&expected);
}

fn long_clips() -> (Clip, Clip) {
    (
        Clip {
            frames: A.frames + EXTRA,
            ..A
        },
        Clip {
            frames: B.frames + EXTRA,
            ..B
        },
    )
}

#[test]
fn late_seek_reads_only_required_pcm() {
    let (first, second) = long_clips();
    check_late_selection(&first, &second, EXTRA);
}

#[test]
fn long_export_uses_fixed_storage_and_no_render_heap() {
    let expected = super::expected_pcm();
    let extra = EXTRA;
    let (first, second) = long_clips();
    let mut a = Fragments::new(&A_AUDIO, 17, first.frames);
    let mut b = Fragments::new(&B_AUDIO, 29, second.frames);
    let mut sink = CheckBytes {
        expected: &expected,
        position: 0,
    };
    let summary = export(
        [(&first, &mut a), (&second, &mut b)],
        &mut sink,
        &[0, 5, 3, 7],
        0..usize::MAX,
        Scope::Project { tail_limit: 6 },
        || false,
    )
    .unwrap();
    assert_eq!((a.position, b.position), (a.end, b.end));
    let Completion::Project(report) = summary.completion else {
        panic!("expected full export")
    };
    assert_eq!(report.consumed, extra + 10);
    assert_eq!(report.drained, 6);
    assert_eq!(report.written, extra + 13);
    assert_eq!(summary.frames, extra + 13);
    assert_eq!(sink.position, summary.frames * FRAME);

    for (channel, period) in summary.channels.iter().zip(EXPECTED) {
        let energy: f64 = period.iter().map(|x| x * x).sum();
        let mean = energy * f64::from(u32::try_from(REPEATS).unwrap())
            / f64::from(u32::try_from(summary.frames).unwrap());
        assert!((channel.rms - mean.sqrt()).abs() < 1e-12);
        assert_eq!(channel.peak.to_bits(), sample_peak(&period).to_bits());
        // Six periods cover both zero-extended edges and every interior 64-tap window.
        let mut short = [0.; 5 * PERIOD + 13];
        for part in short.chunks_mut(PERIOD) {
            part[..period.len()].copy_from_slice(&period);
        }
        assert_eq!(
            channel.true_peak.to_bits(),
            estimated_true_peak(&short).to_bits()
        );
    }
}
