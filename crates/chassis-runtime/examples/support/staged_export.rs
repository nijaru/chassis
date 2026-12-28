//! Single writer in a caller-owned directory. No crash-durability guarantee.

use super::super::{Failure, RejectFlush, RenderStatus, Replay, Scope, Summary, render_from};
use super::{A, A_AUDIO, B, B_AUDIO, FRAME, Fragments};
use chassis_dsp::dynamics::Compressor;
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
};

#[derive(Debug)]
enum Cause {
    Create(io::Error),
    Render(Failure),
    Publish(io::Error),
}

#[derive(Debug)]
struct Failed {
    cause: Cause,
    cleanup: Option<io::Error>,
}

// Never open the destination for writing. A collision is not ours to clean up.
fn replace(
    destination: &Path,
    published: &mut Summary,
    render: impl FnOnce(&mut File) -> Result<Summary, Failure>,
    rename: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> Result<(), Failed> {
    let stage = destination.with_added_extension("part");
    let mut file = File::create_new(&stage).map_err(|error| Failed {
        cause: Cause::Create(error),
        cleanup: None,
    })?;
    // The renderer flushes before returning a summary. Close before renaming
    // or removing the file, including on platforms with open-handle restrictions.
    let result = render(&mut file);
    drop(file);
    let candidate = result.map_err(Cause::Render).and_then(|summary| {
        rename(&stage, destination).map_err(Cause::Publish)?;
        Ok(summary)
    });
    *published = candidate.map_err(|cause| Failed {
        cause,
        cleanup: fs::remove_file(&stage).err(),
    })?;
    Ok(())
}

struct Scratch(PathBuf);

impl Scratch {
    fn create() -> io::Result<Self> {
        let root = std::env::temp_dir();
        for n in 0..100 {
            let path = root.join(format!("chassis-export-{}-{n}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
                Err(error) => return Err(error),
            }
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn export(
    sink: &mut impl Write,
    peak: f64,
    cancel: impl FnMut() -> bool,
) -> Result<Summary, Failure> {
    let mut audio = A_AUDIO;
    audio[0][0] = peak;
    let mut a = Fragments::new(&audio, 3, A.frames);
    let mut b = Fragments::new(&B_AUDIO, 11, B.frames);
    render_from(
        Replay::Capture {
            initial: Compressor::new(48_000., 0., 2., 0., 10.).unwrap(),
            next: 4,
        },
        [(&A, &mut a), (&B, &mut b)],
        sink,
        &[8, 2, 6],
        0..13,
        Scope::Project { tail_limit: 6 },
        cancel,
    )
}

fn probe(summary: &Summary) -> [u64; 2] {
    let point = summary.checkpoint.as_ref().unwrap();
    assert_eq!(point.next, 4);
    point
        .state
        .clone()
        .process_stereo([0.5, -0.25])
        .map(f64::to_bits)
}

fn rename(from: &Path, to: &Path) -> io::Result<()> {
    fs::rename(from, to)
}

#[test]
fn replace_only_after_successful_publication() -> io::Result<()> {
    let scratch = Scratch::create()?;
    let destination = scratch.0.join("mix.pcm");
    let stage = destination.with_added_extension("part");
    let mut published = export(&mut File::create_new(&destination)?, 2., || false).unwrap();
    let previous = fs::read(&destination)?;
    let old = export(&mut io::sink(), 2., || false).unwrap();
    let mut expected = [0; 13 * FRAME];
    let new = export(&mut expected.as_mut_slice(), 10., || false).unwrap();
    assert_ne!(previous, expected);
    assert_ne!(old.channels, new.channels);
    assert_ne!(probe(&old), probe(&new));
    let check_old = |summary: &Summary| {
        assert_eq!(fs::read(&destination).unwrap(), previous);
        assert_eq!(summary.channels, old.channels);
        assert_eq!(probe(summary), probe(&old));
        assert!(!stage.try_exists().unwrap());
    };
    let render = |file: &mut File| export(file, 10., || false);

    fs::write(&stage, b"existing")?;
    let failed = replace(&destination, &mut published, render, rename).unwrap_err();
    assert!(matches!(failed.cause, Cause::Create(e) if e.kind() == io::ErrorKind::AlreadyExists));
    assert!(failed.cleanup.is_none());
    assert_eq!(fs::read(&stage)?, b"existing");
    fs::remove_file(&stage)?;
    check_old(&published);

    let cancel = |file: &mut File| {
        let mut calls = 0;
        let result = export(file, 10., || {
            calls += 1;
            calls == 2
        });
        assert_eq!(file.metadata().unwrap().len(), 5 * 16);
        result
    };
    let failed = replace(&destination, &mut published, cancel, rename).unwrap_err();
    assert!(
        matches!(failed.cause, Cause::Render(Failure::Incomplete(report)) if report.status == RenderStatus::Cancelled)
    );
    assert!(failed.cleanup.is_none());
    check_old(&published);

    let flush_error = |file: &mut File| {
        let result = export(&mut RejectFlush(&mut *file), 10., || false);
        assert_eq!(file.metadata().unwrap().len(), 13 * 16);
        result
    };
    let failed = replace(&destination, &mut published, flush_error, rename).unwrap_err();
    assert!(
        matches!(failed.cause, Cause::Render(Failure::Flush(e)) if e.kind() == io::ErrorKind::BrokenPipe)
    );
    assert!(failed.cleanup.is_none());
    check_old(&published);

    // Inject denial at the rename boundary, independent of user privileges.
    let failed = replace(&destination, &mut published, render, |from, to| {
        assert_eq!(fs::read(from)?, expected);
        assert_eq!(fs::read(to)?, previous);
        Err(io::ErrorKind::PermissionDenied.into())
    })
    .unwrap_err();
    assert!(
        matches!(failed.cause, Cause::Publish(e) if e.kind() == io::ErrorKind::PermissionDenied)
    );
    assert!(failed.cleanup.is_none());
    check_old(&published);

    // Exercise a real rename error too. Its OS error kind is platform-specific.
    let directory = scratch.0.join("album");
    fs::create_dir(&directory)?;
    let failed = replace(&directory, &mut published, render, rename).unwrap_err();
    assert!(matches!(failed.cause, Cause::Publish(_)));
    assert!(failed.cleanup.is_none());
    assert!(directory.is_dir());
    assert!(!directory.with_added_extension("part").try_exists()?);
    check_old(&published);

    replace(&destination, &mut published, render, rename).unwrap();
    assert_eq!(fs::read(&destination)?, expected);
    assert_eq!(published.channels, new.channels);
    assert_eq!(probe(&published), probe(&new));
    assert!(!stage.try_exists()?);
    Ok(())
}
