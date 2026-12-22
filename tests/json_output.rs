use metrological_cbor::cbor::from_hex;
use metrological_cbor::{
    decode, to_json, to_json_with_options, ErrorCode, ToJsonOptions, UnitRegistry,
};

#[test]
fn json_limit_counts_the_complete_escaped_utf16_text() {
    assert_eq!(ToJsonOptions::default().max_output_length, 67_108_864);
    for hex in ["00", "64f09f9880", "a1616182610a420102", "c48219010001"] {
        let item = decode(&from_hex(hex).unwrap()).unwrap();
        let text = to_json(&item).unwrap();
        let mut options = ToJsonOptions {
            max_output_length: text.encode_utf16().count(),
            ..Default::default()
        };
        assert_eq!(
            to_json_with_options(&item, &options, UnitRegistry::standard()).unwrap(),
            text
        );
        options.max_output_length -= 1;
        let err = to_json_with_options(&item, &options, UnitRegistry::standard()).unwrap_err();
        assert_eq!(err.code, ErrorCode::JsonLimit);
    }
}
