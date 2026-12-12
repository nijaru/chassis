//! Byte and resource regressions for the provisional CHSS v1 envelope.

use chassis_runtime::state::{StateDocument, StateEntry, StateLimits, StateValue};

const STATE_V1: &[u8] = include_bytes!("fixtures/state-v1.chss");

#[test]
fn v1_tags_and_payloads_match_the_wire_contract() {
    // Hand-written header and one entry per line, independent of both codecs.
    const WIRE: &[u8] = b"CHSS\x01\0\x01\0\x04\x03\x02\x01\x08\0\0\0x\
        \x01\0\x00\0\x01\0\0\0a\x00\
        \x01\0\x00\0\x01\0\0\0b\x01\
        \x01\0\x01\0\x08\0\0\0c\xfe\xff\xff\xff\xff\xff\xff\xff\
        \x01\0\x02\0\x08\0\0\0d\x08\x07\x06\x05\x04\x03\x02\x81\
        \x01\0\x03\0\x08\0\0\0e\0\0\0\0\0\0\xf8\xbf\
        \x01\0\x04\0\x03\0\0\0f\xc3\xa9\0\
        \x01\0\x05\0\x02\0\0\0g\xce\xbb\
        \x02\0\x06\0\x02\0\0\0\xc3\xa9\0\xff";
    let entries = [
        StateEntry::new("a", StateValue::Boolean(false)),
        StateEntry::new("b", StateValue::Boolean(true)),
        StateEntry::new("c", StateValue::Signed(-2)),
        StateEntry::new("d", StateValue::Unsigned(0x8102_0304_0506_0708)),
        StateEntry::new("e", StateValue::Float(-1.5)),
        StateEntry::new("f", StateValue::Text("é\0".into())),
        StateEntry::new("g", StateValue::Choice("λ".into())),
        StateEntry::new("é", StateValue::Bytes(vec![0, 255])),
    ];
    let decoded = StateDocument::decode(WIRE).unwrap();
    assert_eq!(decoded.component_id(), "x");
    assert_eq!(decoded.schema_version(), 0x0102_0304);
    assert_eq!(decoded.entries(), entries);

    let mut document = StateDocument::new("x", 0x0102_0304).unwrap();
    for entry in entries.into_iter().rev() {
        document.insert(entry).unwrap();
    }
    assert_eq!(document.encode().unwrap(), WIRE);
}

#[test]
fn candidate_default_limits_match_the_documented_reader_budget() {
    assert_eq!(
        StateLimits::default(),
        StateLimits {
            max_total_bytes: 1 << 20,
            max_component_id_bytes: 1024,
            max_entries: 4096,
            max_key_bytes: 4096,
            max_payload_bytes: 1 << 20,
        }
    );
}

#[test]
fn v1_fixture_decodes_and_reencodes_byte_identically() {
    let document = StateDocument::decode(STATE_V1).expect("v1 fixture decodes");

    assert_eq!(document.component_id(), "com.example.effect");
    assert_eq!(document.schema_version(), 1);
    assert_eq!(document.entries().len(), 1);
    assert_eq!(document.entries()[0].key(), "parameter/old_gain");
    assert_eq!(document.entries()[0].value(), &StateValue::Float(0.25));

    assert_eq!(
        document.encode().expect("v1 fixture reencodes").as_slice(),
        STATE_V1
    );
}
