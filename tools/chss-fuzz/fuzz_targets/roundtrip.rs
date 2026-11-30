use chassis_runtime::state::{StateDocument, StateLimits};

pub fn check(input: &[u8], document: &StateDocument, limits: StateLimits) {
    let canonical = document.encode_with_limits(limits).unwrap();
    assert_eq!(canonical.len(), input.len());
    assert_eq!(
        canonical.len(),
        document.encoded_len_with_limits(limits).unwrap()
    );
    let reread = StateDocument::decode_with_limits(&canonical, limits).unwrap();
    assert_eq!(&reread, document);
    assert_eq!(reread.encode_with_limits(limits).unwrap(), canonical);
}
