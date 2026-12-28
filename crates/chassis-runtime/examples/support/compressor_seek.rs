//! Rebuild downstream echoes from an earlier linked compressor checkpoint.

use super::super::{Checkpoint, GainSteps, Replay, render_from, seek_with};
#[cfg(test)]
use super::super::{Failure, MAX};
use super::{
    A, B_AUDIO, Clip, Completion, FRAME, Fragments, PERIOD, Scope, Summary, automated_clips,
};
use chassis_dsp::dynamics::Compressor;

fn fresh() -> Compressor {
    Compressor::new(48_000., 0., 2., 0., 10.).unwrap()
}

// The independent prefix pass is a test oracle, not part of normal export.
#[cfg(test)]
fn prefix(clip: &Clip, reader: &mut Fragments, next: usize) -> std::io::Result<Compressor> {
    let mut state = fresh();
    for start in (0..next).step_by(MAX) {
        let end = (start + MAX).min(next);
        let [left, right] = clip.input(reader, start..end)?;
        for i in 0..end - start {
            state.process_stereo([left[i], right[i]]);
        }
    }
    Ok(state)
}

fn resume(saved: Option<&Checkpoint>, earliest: usize) -> Replay {
    Replay::Compressed(
        saved
            .filter(|point| point.next <= earliest)
            .cloned()
            .unwrap_or_else(|| Checkpoint {
                next: 0,
                state: fresh(),
            }),
    )
}

struct Project {
    first: Clip,
    second: Clip,
    audio: [[f64; 2]; PERIOD],
    saved: Option<Checkpoint>,
}

type Output = [u8; 2 * FRAME];

impl Project {
    fn readers(&self) -> (Fragments, Fragments) {
        (
            Fragments::new(&self.audio, 3, self.first.frames),
            Fragments::new(&B_AUDIO, 11, self.second.frames),
        )
    }

    fn edit(&mut self, frame: usize, value: [f64; 2]) {
        self.audio[frame - self.first.start] = value;
        // The checkpoint includes only frames strictly before next.
        self.saved.take_if(|point| frame < point.next);
    }

    fn reference(&self) -> (Output, Summary) {
        self.export(resume(None, 0), &[5, 0, 3])
    }

    fn export(&self, replay: Replay, schedule: &[u32]) -> (Output, Summary) {
        let (mut a, mut b) = self.readers();
        let mut bytes = [0; 2 * FRAME];
        let end = self.second.end();
        let summary = render_from(
            replay,
            [(&self.first, &mut a), (&self.second, &mut b)],
            &mut bytes.as_mut_slice(),
            schedule,
            end + 1..end + 3,
            Scope::Project { tail_limit: 6 },
            || false,
        )
        .unwrap();
        let Completion::Project(report) = summary.completion else {
            panic!("expected full export")
        };
        assert_eq!((report.consumed, report.drained), (end, 6));
        assert_eq!((a.read_bytes, b.read_bytes), (a.end, b.end));
        (bytes, summary)
    }

    fn capture(&mut self, next: usize, schedule: &[u32], reference: &(Output, Summary)) {
        let (bytes, summary) = self.export(
            Replay::Capture {
                initial: fresh(),
                next,
            },
            schedule,
        );
        assert_eq!(bytes, reference.0);
        assert_eq!(summary.channels, reference.1.channels);
        let point = summary.checkpoint.unwrap();
        assert_eq!(point.next, next);
        #[cfg(test)]
        {
            let (mut a, _) = self.readers();
            let mut expected = prefix(&self.first, &mut a, next).unwrap();
            assert_eq!(
                a.read_bytes,
                next.saturating_sub(self.first.start).min(self.first.frames) * FRAME
            );
            let independent = Checkpoint {
                next,
                state: expected.clone(),
            };
            let origin = if next <= self.second.end() - 6 {
                next
            } else {
                0
            };
            let (output, readings) = self.seek(Some(&independent), origin, &[3, 0, 7]);
            assert_eq!(output, reference.0);
            assert_eq!(readings.channels, reference.1.channels);
            // Probe release without modifying the saved state.
            let mut actual = point.state.clone();
            let probe = [0.5, -0.25];
            assert_eq!(
                actual.process_stereo(probe).map(f64::to_bits),
                expected.process_stereo(probe).map(f64::to_bits)
            );
        }
        self.saved = Some(point);
    }

    fn seek(
        &self,
        saved: Option<&Checkpoint>,
        origin: usize,
        schedule: &[u32],
    ) -> (Output, Summary) {
        let (mut a, mut b) = self.readers();
        let mut bytes = [0; 2 * FRAME];
        let end = self.second.end();
        let summary = seek_with(
            |earliest| resume(saved, earliest),
            [(&self.first, &mut a), (&self.second, &mut b)],
            &mut bytes.as_mut_slice(),
            schedule,
            end + 1..end + 3,
            || false,
        )
        .unwrap();
        assert_eq!(
            summary.completion,
            Completion::Selection {
                consumed: end - origin,
                drained: 6
            }
        );
        for (reader, clip) in [(a, &self.first), (b, &self.second)] {
            assert_eq!(
                reader.read_bytes,
                (clip.end() - origin.max(clip.start)) * FRAME
            );
        }
        (bytes, summary)
    }

    fn compare(&self, origin: usize, reference: &(Output, Summary)) {
        for schedule in [&[0, 8, 8][..], &[1; 20], &[2, 0, 3, 5]] {
            let (bytes, summary) = self.seek(self.saved.as_ref(), origin, schedule);
            assert_eq!(bytes, reference.0);
            assert_eq!(summary.channels, reference.1.channels);
            assert_eq!(summary.frames, 2);
        }
    }
}

#[cfg(test)]
impl Project {
    fn check_full_output(&self, next: usize) {
        // Preallocate both complete test destinations outside the render probe.
        let run = |replay| {
            let (mut a, mut b) = self.readers();
            let mut bytes = Vec::with_capacity((self.second.end() + 3) * FRAME);
            let summary = render_from(
                replay,
                [(&self.first, &mut a), (&self.second, &mut b)],
                &mut bytes,
                &[0, 8, 8],
                0..usize::MAX,
                Scope::Project { tail_limit: 6 },
                || false,
            )
            .unwrap();
            assert_eq!(bytes.len(), (self.second.end() + 3) * FRAME);
            assert_eq!((a.read_bytes, b.read_bytes), (a.end, b.end));
            (bytes, summary)
        };
        let (expected, baseline) = run(resume(None, 0));
        let (actual, captured) = run(Replay::Capture {
            initial: fresh(),
            next,
        });
        assert!(baseline.checkpoint.is_none());
        assert_eq!(captured.checkpoint.unwrap().next, next);
        assert_eq!(actual, expected);
        assert_eq!(captured.channels, baseline.channels);
        assert_eq!(captured.completion, baseline.completion);
    }

    fn check_capture_failures(&mut self, earlier: usize) {
        use super::super::{RejectFlush, RenderStatus};
        use std::io::{self, Write};

        let (mut truncated, _) = self.readers();
        truncated.end = (earlier - self.first.start) * FRAME - 1;
        assert!(matches!(prefix(&self.first, &mut truncated, earlier),
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof));
        let end = self.second.end();
        let next = earlier - 1;
        let after = next.div_ceil(MAX) * MAX;
        let mut attempt = |target, truncate: bool, cancel: bool, mut sink: &mut dyn Write| {
            let (mut a, mut b) = self.readers();
            if truncate {
                b.end -= 1;
            }
            let mut calls = 0;
            let result = render_from(
                Replay::Capture {
                    initial: fresh(),
                    next: target,
                },
                [(&self.first, &mut a), (&self.second, &mut b)],
                &mut sink,
                &[],
                end + 1..end + 3,
                Scope::Project { tail_limit: 6 },
                || {
                    calls += 1;
                    cancel && calls > after / MAX
                },
            );
            if target > end {
                assert_eq!((a.read_bytes, b.read_bytes), (0, 0));
            } else {
                assert!(a.position + self.first.start * FRAME >= after * FRAME);
            }
            let summary = result?;
            self.saved = summary.checkpoint;
            Ok::<_, Failure>(())
        };
        assert!(matches!(
            attempt(end + 1, false, false, &mut io::sink()),
            Err(Failure::InvalidCheckpoint)
        ));
        assert!(matches!(attempt(next, false, true, &mut io::sink()),
            Err(Failure::Incomplete(report)) if report.status == RenderStatus::Cancelled && report.consumed == after));
        assert!(matches!(attempt(next, true, false, &mut io::sink()),
            Err(Failure::Input(error)) if error.kind() == io::ErrorKind::UnexpectedEof));
        let mut bytes = [0; 2 * FRAME];
        let mut short = &mut bytes[..FRAME];
        assert!(matches!(attempt(next, false, false, &mut short),
            Err(Failure::Output(error)) if error.kind() == io::ErrorKind::WriteZero));
        assert!(
            matches!(attempt(next, false, false, &mut RejectFlush(bytes.as_mut_slice())),
            Err(Failure::Flush(error)) if error.kind() == io::ErrorKind::BrokenPipe)
        );
        assert_eq!(self.saved.as_ref().unwrap().next, earlier);
        self.compare(earlier, &self.reference());
    }
}

pub(super) fn verify(extra: usize) {
    let (_, second) = automated_clips(extra);
    let mut project = Project {
        first: Clip {
            start: extra - 10,
            frames: PERIOD,
            gain: GainSteps::prepare(&[(1, 0.5), (extra + 5, 0.25)]).unwrap(),
            ..A
        },
        second,
        audio: [[0.; 2]; PERIOD],
        saved: None,
    };
    // A left transient reduces a later right sample via the linked detector.
    let transient = project.first.start;
    project.edit(transient, [10., 0.]);
    project.edit(extra + 4, [0., 1.]);
    project.edit(extra + 5, [1., 1.]);
    let reference = project.reference();
    let right = f64::from_le_bytes(reference.0[8..16].try_into().unwrap());
    // 10 dB initial reduction, 14 release steps, half gain and a half-level echo.
    let reduction = 10. * (-14.0_f64 / 480.).exp();
    assert!((right - 0.25 * 10.0_f64.powf(-reduction / 20.)).abs() < 1e-14);

    let earliest = extra + 4;
    let cold = Checkpoint {
        next: earliest,
        state: fresh(),
    };
    let (wrong, _) = project.seek(Some(&cold), earliest, &[]);
    assert_eq!(wrong[8..16], 0.25_f64.to_le_bytes());
    assert_ne!(wrong, reference.0);

    let earlier = extra - 3;
    // Initial zero call, input end, too late, exact preroll, block end and interior split.
    for next in [
        0,
        project.second.end(),
        earliest + 1,
        earliest,
        extra,
        earlier,
    ] {
        project.capture(next, &[0, 8, 8], &reference);
        project.compare(if next > earliest { 0 } else { next }, &reference);
    }
    // The five-frame first block moves this target to a block boundary.
    project.capture(earlier, &[5, 0, 8], &reference);
    project.compare(earlier, &reference);
    #[cfg(test)]
    {
        project.check_full_output(earlier);
        project.check_capture_failures(earlier);
    }
    // Editing the next input leaves the checkpoint valid. Editing its prefix does not.
    project.edit(earlier, [20., 0.]);
    let boundary = project.reference();
    assert_ne!(boundary.0, reference.0);
    project.compare(earlier, &boundary);
    project.edit(earlier, [0., 0.]);
    let stale = project.saved.clone();
    project.edit(transient, [1., 0.]);
    assert!(project.saved.is_none());
    let edited = project.reference();
    assert_ne!(project.seek(stale.as_ref(), earlier, &[]).0, edited.0);
    project.compare(0, &edited);
    println!(
        "Linked release: right echo {right:.6} vs 0.25 cold; captured {} bytes during export.",
        size_of::<Checkpoint>()
    );
}
