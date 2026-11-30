//! Decode actual REAPER-saved CLAP state with the workspace's canonical codec.
use chassis_runtime::state::{StateDocument, StateEntry, StateValue};
use std::{env, fs};

fn main() {
    let mut args = env::args_os().skip(1).peekable();
    if args.peek().is_some_and(|arg| arg == "--write-delay-states") {
        args.next();
        let paths = [
            args.next().expect("short delay path"),
            args.next().expect("long delay path"),
        ];
        assert!(args.next().is_none(), "expected two output paths");
        for (long, path) in [false, true].into_iter().zip(paths) {
            let mut state = StateDocument::new("org.nijaru.chassis.delayed-probe", 1).unwrap();
            state
                .insert(StateEntry::parameter("long-delay", StateValue::Float(0.0)))
                .unwrap();
            state
                .insert(StateEntry::new(
                    "state/long-delay",
                    StateValue::Boolean(long),
                ))
                .unwrap();
            fs::write(path, state.encode().unwrap()).unwrap();
        }
        return;
    }

    let mut expected = StateDocument::new("org.nijaru.chassis.conformance", 1).unwrap();
    for (key, value) in [
        ("bypass", StateValue::Boolean(false)),
        ("mode", StateValue::Choice("clean".into())),
        ("trim", StateValue::Float(0.25)),
    ] {
        expected.insert(StateEntry::parameter(key, value)).unwrap();
    }
    for path in args {
        let bytes = fs::read(&path).unwrap();
        let saved = StateDocument::decode(&bytes).unwrap();
        assert_eq!(saved, expected, "{path:?}");
        assert_eq!(saved.encode().unwrap(), bytes, "noncanonical {path:?}");
    }
}
