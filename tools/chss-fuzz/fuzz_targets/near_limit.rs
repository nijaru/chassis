#![no_main]

mod roundtrip;

use std::sync::LazyLock;

use chassis_runtime::state::{
    StateDecodeError, StateDocument, StateEntry, StateLimits, StateValue,
};
use libfuzzer_sys::fuzz_target;

// Start with one valid document exactly at the total limit. The fuzz input is
// a compact recipe, so libFuzzer cannot shrink away the large decode workload.
static SEED: LazyLock<Vec<u8>> = LazyLock::new(|| {
    let limits = StateLimits::default();
    let mut document = StateDocument::new("test.chss", 1).unwrap();
    let entry = |bytes| StateEntry::new("state/payload", StateValue::Bytes(bytes));
    document.insert(entry(Vec::new())).unwrap();
    let overhead = document.encoded_len_with_limits(limits).unwrap();
    let mut document = StateDocument::new("test.chss", 1).unwrap();
    document
        .insert(entry(vec![0x5a; limits.max_total_bytes - overhead]))
        .unwrap();
    let bytes = document.encode_with_limits(limits).unwrap();
    assert_eq!(bytes.len(), limits.max_total_bytes);
    roundtrip::check(&bytes, &document, limits);
    bytes
});

fuzz_target!(|recipe: &[u8]| {
    let limits = StateLimits::default();
    let mut input = SEED.clone();
    let control = recipe.first().copied().unwrap_or(0);
    let delta = usize::from(recipe.get(1).copied().unwrap_or(0)) + 1;
    match control % 4 {
        1 => input.truncate(input.len() - delta),
        2 => input.resize(input.len() + delta, 0),
        _ => {}
    }

    // Bias mutations toward the metadata, but also reach arbitrary positions
    // in the payload. XOR zero and an empty recipe preserve valid long inputs.
    let (patches, _) = recipe.get(2..).unwrap_or_default().as_chunks::<4>();
    for &[low, high, bank, xor] in patches {
        let address = usize::from(low) | (usize::from(high) << 8) | (usize::from(bank) << 16);
        let region = if bank & 0x80 == 0 { 64 } else { input.len() };
        input[address % region] ^= xor;
    }

    let decoded = StateDocument::decode_with_limits(&input, limits);
    if input.len() > limits.max_total_bytes {
        assert_eq!(
            decoded,
            Err(StateDecodeError::TotalSizeTooLarge {
                actual: input.len(),
                maximum: limits.max_total_bytes,
            })
        );
    } else if let Ok(document) = decoded {
        roundtrip::check(&input, &document, limits);
    }
});
