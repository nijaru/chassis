#![no_main]

mod roundtrip;

use chassis_runtime::state::{StateDocument, StateLimits};
use libfuzzer_sys::fuzz_target;

const SMALL: StateLimits = StateLimits {
    max_total_bytes: 256,
    max_component_id_bytes: 20,
    max_entries: 8,
    max_key_bytes: 24,
    max_payload_bytes: 128,
};

fuzz_target!(|input: &[u8]| {
    let default = StateLimits::default();
    let decoded = StateDocument::decode_with_limits(input, default);
    if let Ok(document) = StateDocument::decode_with_limits(input, SMALL) {
        assert_eq!(decoded.as_ref().ok(), Some(&document));
        roundtrip::check(input, &document, SMALL);
    }
    if let Ok(document) = decoded {
        roundtrip::check(input, &document, default);
    }
});
