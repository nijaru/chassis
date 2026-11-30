//! Decode actual REAPER-saved CLAP state with the workspace's canonical codec.
use chassis_runtime::state::{StateDocument, StateEntry, StateValue};
use std::{env, fs};

fn main() {
    let mut expected = StateDocument::new("org.nijaru.chassis.conformance", 1).unwrap();
    for (key, value) in [
        ("bypass", StateValue::Boolean(false)),
        ("mode", StateValue::Choice("clean".into())),
        ("trim", StateValue::Float(0.25)),
    ] {
        expected.insert(StateEntry::parameter(key, value)).unwrap();
    }
    for path in env::args_os().skip(1) {
        let bytes = fs::read(&path).unwrap();
        let saved = StateDocument::decode(&bytes).unwrap();
        assert_eq!(saved, expected, "{path:?}");
        assert_eq!(saved.encode().unwrap(), bytes, "noncanonical {path:?}");
    }
}
