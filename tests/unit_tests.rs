use metrological_cbor::cbor::{
    decode_f16, from_hex, to_hex_upper, try_encode_f16, CborValue, DecodeLimits,
};
use metrological_cbor::sha256::sha256_hex;
use metrological_cbor::{
    decode, decode_with_options, encode, from_json, from_json_with_options, to_json, BigInt,
    Decimal, Distribution, Document, DocumentKey, DocumentValue, ErrorCode, Measurement, Prefix,
    ReadingMode, Uncertainty, Unit, UnitExponent, UnitExpr, UnitFactor, UnitRegistry,
};

#[test]
fn bigint_boundaries_and_cbor() {
    for n in [
        BigInt::from_i64(0),
        BigInt::from_i64(23),
        BigInt::from_i64(24),
        BigInt::from_i64(-1),
        BigInt::from_i64(-24),
        BigInt::from_i64(-25),
        BigInt::from_u64(u64::MAX),
        BigInt::from_i128(-(1i128 << 64)),
        BigInt::from_i128(-(1i128 << 64) - 1),
        BigInt::from_u128(1u128 << 64),
        BigInt::from_ascii_digits(false, b"123456789012345678901234567890").unwrap(),
        BigInt::from_ascii_digits(true, b"123456789012345678901234567890").unwrap(),
    ] {
        let encoded = encode(&CborValue::Int(n.clone())).unwrap();
        let decoded = decode_with_options(&encoded, &DecodeLimits::DEFAULT, true).unwrap();
        assert_eq!(decoded, CborValue::Int(n));
    }

    assert_eq!(
        to_hex_upper(&encode(&CborValue::Int(BigInt::from_i128(-(1i128 << 64)))).unwrap()),
        "3BFFFFFFFFFFFFFFFF"
    );
    assert_eq!(
        to_hex_upper(&encode(&CborValue::Int(BigInt::from_u128(1u128 << 64))).unwrap()),
        "C249010000000000000000"
    );
}

#[test]
fn float16_roundtrips_and_preferred_encoding() {
    for bits in [
        0x0000u16, // +0.0
        0x8000,    // -0.0
        0x0001,    // smallest subnormal
        0x03FF,    // largest subnormal
        0x0400,    // smallest normal
        0x3C00,    // 1.0
        0x3E00,    // 1.5
        0x4800,    // 8.0
        0x7BFF,    // max finite f16
        0x7C00,    // +Inf
        0xFC00,    // -Inf
        0x7E00,    // canonical NaN
    ] {
        let v = decode_f16(bits);
        assert_eq!(try_encode_f16(v), Some(bits), "failed for f16 0x{bits:04X}");
    }
    // Non-canonical NaN rejected in deterministic mode
    assert_eq!(
        decode_with_options(&from_hex("F97E01").unwrap(), &DecodeLimits::DEFAULT, true)
            .unwrap_err()
            .code,
        ErrorCode::NonDeterministic
    );
    // 1.0 encoded as f64 rejected in deterministic mode, accepted in lenient mode
    let f64_one = from_hex("FB3FF0000000000000").unwrap();
    assert_eq!(
        decode_with_options(&f64_one, &DecodeLimits::DEFAULT, true)
            .unwrap_err()
            .code,
        ErrorCode::NonDeterministic
    );
    let val = decode(&f64_one).unwrap();
    assert_eq!(to_hex_upper(&encode(&val).unwrap()), "F93C00");
}

#[test]
fn measurement_roundtrip_and_scale_preservation() {
    let energy = Measurement::parse("1.10 kWh").unwrap();
    assert_eq!(energy.unit(), &UnitExpr::named(Unit::WattHour));
    assert_eq!(energy.prefix(), Prefix::Kilo);

    let wire = energy.to_cbor().unwrap();
    assert_eq!(to_hex_upper(&wire), "D9ACDC83C48221186E0203");
    let received = Measurement::from_cbor(&wire).unwrap();
    assert_eq!(received.to_text(), "1.10 kWh");
    assert_eq!(received, energy);

    let coarser = Measurement::parse("1.1 kWh").unwrap();
    assert_ne!(energy, coarser);
    assert_ne!(energy.to_cbor().unwrap(), coarser.to_cbor().unwrap());
}

#[test]
fn all_standard_units_and_prefixes_roundtrip() {
    let reg = UnitRegistry::standard();
    assert_eq!(reg.len(), 50);
    for &unit in Unit::ALL {
        let m = Measurement::new(Decimal::from_int(5).unwrap(), unit, Prefix::None, None).unwrap();
        let wire = m.to_cbor().unwrap();
        let back = Measurement::from_cbor(&wire).unwrap();
        assert_eq!(back, m);
        assert_eq!(Measurement::parse(&m.to_text()).unwrap(), m);
    }

    for &prefix in Prefix::NON_EMPTY_LONGEST_FIRST {
        let m = Measurement::new(Decimal::from_int(2).unwrap(), Unit::Volt, prefix, None).unwrap();
        let text = m.to_text();
        assert_eq!(Measurement::parse(&text).unwrap(), m, "prefix text: {text}");
    }
}

#[test]
fn uncertainty_full_map_and_unity_preservation() {
    let voltage = Measurement::new(
        Decimal::parse("230.00").unwrap(),
        Unit::Volt,
        Prefix::None,
        Some(
            Uncertainty::new(
                Decimal::parse("0.12").unwrap(),
                Some(Decimal::from_int(2).unwrap()),
                Some(Decimal::parse("0.95").unwrap()),
                Some(Distribution::Normal),
                Some(Decimal::from_int(45).unwrap()),
            )
            .unwrap(),
        ),
    )
    .unwrap();
    assert_eq!(
        voltage.to_text(),
        "(230.00 ±0.12) V, k=2, p=0.95, dist=normal, ν=45"
    );
    assert_eq!(Measurement::from_json(&voltage.to_json()).unwrap(), voltage);
    assert_eq!(
        Measurement::from_cbor(&voltage.to_cbor().unwrap()).unwrap(),
        voltage
    );

    // Explicit k=1.00 is preserved in typed CBOR roundtrip, omitted in text.
    let raw = from_hex("D9ACDC84050500A2010102C482211864").unwrap();
    let m = Measurement::from_cbor(&raw).unwrap();
    assert_eq!(
        to_hex_upper(&m.to_cbor().unwrap()),
        "D9ACDC84050500A2010102C482211864"
    );
    assert_eq!(m.to_text(), "(5 ±1) V");
    let from_text = Measurement::parse("(5 ±1) V, k=1.00").unwrap();
    assert_eq!(
        to_hex_upper(&from_text.to_cbor().unwrap()),
        "D9ACDC8405050001"
    );
}

#[test]
fn text_normalization_and_compound_units() {
    assert_eq!(Measurement::parse("5.0e-3 A").unwrap().to_text(), "0.0050 A");
    assert_eq!(Measurement::parse("3 μOhm").unwrap().to_text(), "3 µΩ");
    assert_eq!(
        Measurement::parse("9.81 m*s⁻²").unwrap().to_text(),
        "9.81 m·s^-2"
    );
    assert_eq!(
        Measurement::parse("(12 +-0.10) V, nu=5, dist=t")
            .unwrap()
            .to_text(),
        "(12 ±0.10) V, dist=student-t, ν=5"
    );
    assert_eq!(
        Measurement::parse("1.25×10^-2 d").unwrap().to_text(),
        "1.25×10^-2 d"
    );
    assert_eq!(
        Measurement::parse("5×10^3 m²").unwrap().to_text(),
        "5×10^3 m²"
    );
    assert!(Measurement::parse("5 km²").is_err());
    assert!(Measurement::parse("5 km2").is_err());

    let unit = UnitExpr::product(vec![
        UnitFactor::unit(Unit::Pascal),
        UnitFactor::new(Unit::Meter, UnitExponent::rational(1, 2).unwrap()),
    ])
    .unwrap();
    let toughness =
        Measurement::new(Decimal::parse("12.30").unwrap(), unit, Prefix::None, None).unwrap();
    assert_eq!(toughness.to_text(), "12.30 Pa·m^1/2");
    assert_eq!(Measurement::parse(&toughness.to_text()).unwrap(), toughness);
}

#[test]
fn prefix_conversion_and_celsius_rejection() {
    let reading = Measurement::parse("(1.230 ±0.010) kWh, k=2").unwrap();
    let base = reading.to_prefix(Prefix::None).unwrap();
    assert_eq!(base.to_text(), "(1230 ±10) Wh, k=2");
    assert_eq!(base.to_prefix(Prefix::Kilo).unwrap(), reading);

    let temp = Measurement::parse("21.5 °C").unwrap();
    let err = temp.to_prefix(Prefix::Milli).unwrap_err();
    assert_eq!(err.code, ErrorCode::Unit);
}

#[test]
fn private_unit_registry_isolation() {
    let std_reg = UnitRegistry::standard();
    assert_eq!(std_reg.len(), 50);

    let reg = std_reg.register(40000, "pulse", &["pulses"]).unwrap();
    assert_eq!(std_reg.len(), 50);
    assert_eq!(reg.len(), 51);
    assert_eq!(reg.find_id("pulses"), Some(40000));
    assert_eq!(std_reg.find_id("pulses"), None);

    assert_eq!(
        reg.register(40000, "other", &[]).unwrap_err().code,
        ErrorCode::Unit
    );
    assert_eq!(
        reg.register(40001, "pulses", &[]).unwrap_err().code,
        ErrorCode::Unit
    );
    assert_eq!(
        reg.register(32767, "bad", &[]).unwrap_err().code,
        ErrorCode::Unit
    );
    assert_eq!(
        reg.register(40002, "bad unit", &[]).unwrap_err().code,
        ErrorCode::Unit
    );

    let m = Measurement::parse_with_registry("1.20 kpulses", &reg).unwrap();
    assert_eq!(m.to_text(), "1.20 kpulse");
    let wire = m.to_cbor().unwrap();
    assert_eq!(
        Measurement::from_cbor(&wire).unwrap_err().code,
        ErrorCode::Unit
    );
    assert_eq!(
        Measurement::from_cbor_with_options(&wire, &DecodeLimits::DEFAULT, true, &reg).unwrap(),
        m
    );
}

#[test]
fn cbor_limits_and_error_codes() {
    // Trailing bytes
    let err = decode(&from_hex("0102").unwrap()).unwrap_err();
    assert_eq!(err.code, ErrorCode::Trailing);
    assert_eq!(err.offset, Some(1));

    // Truncated CBOR
    let err = decode(&from_hex("8201").unwrap()).unwrap_err();
    assert_eq!(err.code, ErrorCode::Truncated);
    assert_eq!(err.offset, Some(2));

    // Invalid UTF-8 offset
    let err = decode(&from_hex("63616280").unwrap()).unwrap_err();
    assert_eq!(err.code, ErrorCode::Utf8);
    assert_eq!(err.offset, Some(3));

    // Duplicate map keys
    let err = decode(&from_hex("A2616101616102").unwrap()).unwrap_err();
    assert_eq!(err.code, ErrorCode::DuplicateKey);

    // Map key order in deterministic mode
    let err = decode_with_options(
        &from_hex("A2616201616102").unwrap(),
        &DecodeLimits::DEFAULT,
        true,
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::NonDeterministic);

    // Depth limit
    let limits = DecodeLimits {
        max_depth: 2,
        ..DecodeLimits::DEFAULT
    };
    assert!(decode_with_options(&from_hex("818100").unwrap(), &limits, false).is_ok());
    assert_eq!(
        decode_with_options(&from_hex("81818100").unwrap(), &limits, false)
            .unwrap_err()
            .code,
        ErrorCode::Depth
    );
}

#[test]
fn document_roundtrip_and_limits() {
    let reg = UnitRegistry::standard()
        .register(40000, "pulse", &[])
        .unwrap();
    let mut doc = Document::from_json_with_options(
        r#"{"counts":["12 pulse"],"price":0.30}"#,
        ReadingMode::Auto,
        &DecodeLimits::DEFAULT,
        &reg,
    )
    .unwrap();
    if let DocumentValue::Map(ref mut entries) = doc.data {
        for (k, v) in entries.iter_mut() {
            if k == &DocumentKey::Text("counts".to_string()) {
                if let DocumentValue::Array(ref mut arr) = v {
                    arr.push(DocumentValue::Measurement(
                        Measurement::parse_with_registry("15 pulse", &reg).unwrap(),
                    ));
                }
            }
        }
    }
    let wire = doc.to_cbor().unwrap();
    let decoded =
        Document::from_cbor_with_options(&wire, &DecodeLimits::DEFAULT, true, &reg).unwrap();
    assert_eq!(
        decoded.to_json().unwrap(),
        r#"{"price":0.30,"counts":["12 pulse","15 pulse"]}"#
    );

    let no_auto = from_json(r#""5 A""#).unwrap();
    assert_eq!(to_hex_upper(&no_auto), "63352041");

    let with_auto = from_json_with_options(
        r#""5 A""#,
        ReadingMode::Auto,
        &DecodeLimits::DEFAULT,
        UnitRegistry::standard(),
    )
    .unwrap();
    assert_eq!(to_hex_upper(&with_auto), "D9ACDC820504");

    let payload = Measurement::parse("1.10 kWh").unwrap().to_cbor().unwrap();
    let limits = DecodeLimits {
        max_input_bytes: Some(8),
        ..DecodeLimits::DEFAULT
    };
    let err = Measurement::from_cbor_with_options(&payload, &limits, true, UnitRegistry::standard())
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::Input);
    assert_eq!(err.offset, Some(0));
}

#[test]
fn sha256_known_vectors() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn json_to_cbor_and_to_json_edge_cases() {
    let bytes = from_json("1e100").unwrap();
    assert_eq!(
        to_hex_upper(&bytes),
        "C2582A1249AD2594C37CEB0B2784C4CE0BF38ACE408E211A7CAAB24308A82E8F10000000000000000000000000"
    );
    let val = decode(&bytes).unwrap();
    assert_eq!(to_json(&val).unwrap(), format!("1{}", "0".repeat(100)));

    assert_eq!(to_hex_upper(&from_json("-0.0").unwrap()), "C4822000");

    assert_eq!(
        from_json(r#""\uD800""#).unwrap_err().code,
        ErrorCode::Utf8
    );

    assert_eq!(
        to_hex_upper(&from_json(r#""\uD83D\uDE00""#).unwrap()),
        "64F09F9880"
    );

    // Duplicate JSON keys rejected
    assert_eq!(
        from_json(r#"{"a":1,"a":2}"#).unwrap_err().code,
        ErrorCode::DuplicateKey
    );

    // Epoch boundaries
    let first = decode(&from_hex("C13B0000000E7791F6FF").unwrap()).unwrap();
    assert_eq!(to_json(&first).unwrap(), "\"0001-01-01T00:00:00.000Z\"");
    let last = decode(&from_hex("C1FB424D7FFA20BFFFDF").unwrap()).unwrap();
    assert_eq!(to_json(&last).unwrap(), "\"9999-12-31T23:59:59.999Z\"");
    let before = decode(&from_hex("C13B0000000E7791F700").unwrap()).unwrap();
    assert!(to_json(&before).is_err());
    let after = decode(&from_hex("C11B0000003AFFF44180").unwrap()).unwrap();
    assert!(to_json(&after).is_err());
}

#[test]
fn decimal_arithmetic_and_standard_uncertainty() {
    use metrological_cbor::RoundingMode;
    use std::cmp::Ordering;

    let a = Decimal::parse("1218.35").unwrap();
    let b = Decimal::parse("1200.00").unwrap();
    assert_eq!(a.checked_sub(&b).unwrap(), Decimal::parse("18.35").unwrap());
    assert_eq!(
        Decimal::parse("1.1").unwrap().checked_add(&Decimal::parse("0.25").unwrap()).unwrap(),
        Decimal::parse("1.35").unwrap()
    );
    assert_eq!(
        Decimal::parse("5.00").unwrap().compare_quantity(&Decimal::from_int(5).unwrap()),
        Ordering::Equal
    );

    // Rounding modes on 5 / 2 = 2.5 -> scale 0
    let five = Decimal::from_int(5).unwrap();
    let two = Decimal::from_int(2).unwrap();
    assert_eq!(five.divide(&two, 0, RoundingMode::HalfEven).unwrap().to_string(), "2");
    assert_eq!(five.divide(&two, 0, RoundingMode::HalfUp).unwrap().to_string(), "3");
    assert_eq!(five.divide(&two, 0, RoundingMode::Truncate).unwrap().to_string(), "2");

    // 7 / 2 = 3.5 -> HalfEven rounds to 4
    let seven = Decimal::from_int(7).unwrap();
    assert_eq!(seven.divide(&two, 0, RoundingMode::HalfEven).unwrap().to_string(), "4");

    // Multi-limb BigInt division
    let huge = BigInt::from_ascii_digits(false, b"100000000000000000000000000000000").unwrap();
    let div = BigInt::from_ascii_digits(false, b"30000000000000000000").unwrap();
    let (q, r) = huge.div_rem(&div).unwrap();
    assert_eq!(&(&q * &div) + &r, huge);

    // GUM standard uncertainty u = U / k
    let v = Measurement::parse("(230.00 ±0.12) V, k=2").unwrap();
    assert!(v.uncertainty().unwrap().is_map_form());
    assert_eq!(
        v.standard_uncertainty(3, RoundingMode::HalfEven).unwrap().unwrap().to_string(),
        "0.060"
    );
    let bare = Measurement::parse("(5.0 ±0.2) A").unwrap();
    assert!(!bare.uncertainty().unwrap().is_map_form());
    assert_eq!(
        bare.standard_uncertainty(2, RoundingMode::HalfEven).unwrap().unwrap().to_string(),
        "0.20"
    );
}

#[test]
fn quantity_comparison_and_compound_unit_equivalence() {
    use std::cmp::Ordering;

    let ma = Measurement::parse("5.0 mA").unwrap();
    let a = Measurement::parse("0.005 A").unwrap();
    assert_ne!(ma, a);
    assert!(ma.same_quantity(&a));
    assert_eq!(ma.compare_quantity(&a).unwrap(), Ordering::Equal);
    assert_eq!(ma.total_exponent(), -4);
    assert_eq!(a.total_exponent(), -3);

    // Commutative compound unit comparison
    let acc1 = Measurement::parse("9.81 m·s^-2").unwrap();
    let acc2 = Measurement::parse("9.81 s^-2·m").unwrap();
    assert_ne!(acc1, acc2);
    assert!(acc1.same_quantity(&acc2));

    // Different units cannot be compared
    let wh = Measurement::parse("1 Wh").unwrap();
    let j = Measurement::parse("3600 J").unwrap();
    assert_eq!(wh.compare_quantity(&j).unwrap_err().code, ErrorCode::Unit);

    // Affine Celsius cannot be compared across different prefixes
    let c0 = Measurement::parse("20 °C").unwrap();
    let c1 = Measurement::parse("20000 m°C").unwrap();
    assert!(c1.is_prefixed_affine());
    assert_eq!(c0.compare_quantity(&c1).unwrap_err().code, ErrorCode::Prefix);
    assert!(c0.same_quantity(&Measurement::parse("20.0 °C").unwrap()));
}

#[test]
fn ascii_formatting_and_diagnostic_notation() {
    use metrological_cbor::diagnostic;

    let m = Measurement::parse("(230.00 ±0.12) V, k=2, p=0.95, dist=normal, ν=45").unwrap();
    assert_eq!(
        m.to_ascii(),
        "(230.00 +/-0.12) V, k=2, p=0.95, dist=normal, nu=45"
    );
    assert_eq!(Measurement::parse(&m.to_ascii()).unwrap(), m);

    let comp = Measurement::parse("9.81 m·s^-2").unwrap();
    assert_eq!(comp.to_ascii(), "9.81 m*s^-2");

    let scaled = Measurement::parse("5×10^3 m²").unwrap();
    assert_eq!(scaled.to_ascii(), "5x10^3 m²");
    assert_eq!(Measurement::parse(&scaled.to_ascii()).unwrap(), scaled);

    // Dimensionless unit with prefix uses explicit scale (never "k1")
    let dim = Measurement::new(Decimal::from_int(5).unwrap(), Unit::One, Prefix::Kilo, None).unwrap();
    assert_eq!(dim.to_text(), "5×10^3 1");
    assert_eq!(dim.to_ascii(), "5x10^3 1");
    assert_eq!(Measurement::parse(&dim.to_text()).unwrap(), dim);

    // Diagnostic notation matches RFC 8949 §8 and spec §5
    let raw = decode(&from_hex("D9ACDC83C4822018320422").unwrap()).unwrap();
    assert_eq!(diagnostic(&raw), "44252([4([-1, 50]), 4, -3])");
    let blob = decode(&from_hex("A164626C6F6244DEADBEEF").unwrap()).unwrap();
    assert_eq!(diagnostic(&blob), "{\"blob\": h'deadbeef'}");
    assert_eq!(diagnostic(&CborValue::Float(1.0)), "1.0");
    assert_eq!(diagnostic(&CborValue::Float(-0.0)), "-0.0");
    assert_eq!(diagnostic(&CborValue::Float(f64::NAN)), "NaN");
    assert_eq!(diagnostic(&CborValue::Undefined), "undefined");
    assert_eq!(diagnostic(&CborValue::Simple(16)), "simple(16)");
}

#[test]
fn json_pointers_predicates_and_to_json_options() {
    use metrological_cbor::{
        base64url_decode, base64url_encode, from_json_with_policy, parse_json_pointer,
        to_json_pointer, to_json_with_options, BytesEncoding, FloatMode, FormatOptions,
        JsonPathSegment, MapKeyMode, ReadingPolicy, ToJsonOptions, UnknownTagMode,
    };

    // RFC 6901 pointer encoding/decoding
    let path = vec![
        JsonPathSegment::Key("a/b".to_string()),
        JsonPathSegment::Index(0),
        JsonPathSegment::Key("m~n".to_string()),
    ];
    let ptr = to_json_pointer(&path);
    assert_eq!(ptr, "/a~1b/0/m~0n");
    assert_eq!(parse_json_pointer(&ptr).unwrap(), vec!["a/b", "0", "m~n"]);
    assert!(parse_json_pointer("no-leading-slash").is_err());
    assert!(parse_json_pointer("/bad~2escape").is_err());

    // Selective conversion via JSON Pointers: "/label" stays text, "/energy" becomes tag 44252
    let src = r#"{"label":"5 A","energy":"1.10 kWh","readings":["10 A","20 A"]}"#;
    let cbor = from_json_with_policy(
        src,
        ReadingPolicy::Pointers(&["/energy", "/readings/1"]),
        &DecodeLimits::DEFAULT,
        UnitRegistry::standard(),
    )
    .unwrap();
    let doc = Document::from_cbor(&cbor).unwrap();
    if let DocumentValue::Map(entries) = &doc.data {
        let get = |k: &str| {
            entries
                .iter()
                .find(|(ek, _)| ek == &DocumentKey::Text(k.to_string()))
                .map(|(_, v)| v)
                .unwrap()
        };
        assert_eq!(get("label"), &DocumentValue::Text("5 A".to_string()));
        assert!(matches!(get("energy"), DocumentValue::Measurement(_)));
        if let DocumentValue::Array(arr) = get("readings") {
            assert_eq!(arr[0], DocumentValue::Text("10 A".to_string()));
            assert!(matches!(arr[1], DocumentValue::Measurement(_)));
        } else {
            panic!("expected array");
        }
    }

    // Invalid reading at an explicitly named pointer MUST fail
    let bad = r#"{"energy":"not a reading"}"#;
    assert!(from_json_with_policy(
        bad,
        ReadingPolicy::Pointers(&["/energy"]),
        &DecodeLimits::DEFAULT,
        UnitRegistry::standard(),
    )
    .is_err());

    // Predicate policy
    let cbor_pred = from_json_with_policy(
        src,
        ReadingPolicy::Predicate(&|_val, ptr| ptr.starts_with("/readings/")),
        &DecodeLimits::DEFAULT,
        UnitRegistry::standard(),
    )
    .unwrap();
    let doc_pred = Document::from_cbor(&cbor_pred).unwrap();
    if let DocumentValue::Map(entries) = &doc_pred.data {
        let readings = entries
            .iter()
            .find(|(k, _)| k == &DocumentKey::Text("readings".to_string()))
            .unwrap();
        if let DocumentValue::Array(arr) = &readings.1 {
            assert!(matches!(arr[0], DocumentValue::Measurement(_)));
            assert!(matches!(arr[1], DocumentValue::Measurement(_)));
        }
    }

    // Configurable ToJsonOptions
    let blob = CborValue::Bytes(vec![0xDE, 0xAD, 0xBE, 0xEF]);
    assert_eq!(
        to_json_with_options(
            &blob,
            &ToJsonOptions { bytes: BytesEncoding::Hex, ..Default::default() },
            UnitRegistry::standard(),
        )
        .unwrap(),
        "\"deadbeef\""
    );
    assert_eq!(
        to_json_with_options(
            &blob,
            &ToJsonOptions { bytes: BytesEncoding::Base64, ..Default::default() },
            UnitRegistry::standard(),
        )
        .unwrap(),
        "\"3q2+7w==\""
    );
    assert!(to_json_with_options(
        &blob,
        &ToJsonOptions { bytes: BytesEncoding::Error, ..Default::default() },
        UnitRegistry::standard(),
    )
    .is_err());

    // Stringify integer map keys & unknown tag diagnostic notation
    let cose_like = CborValue::Map(vec![(
        CborValue::Int(BigInt::from_i64(1)),
        CborValue::Tag(999, Box::new(CborValue::Int(BigInt::from_i64(42)))),
    )]);
    assert_eq!(
        to_json_with_options(
            &cose_like,
            &ToJsonOptions {
                map_keys: MapKeyMode::Stringify,
                unknown_tags: UnknownTagMode::Diagnostic,
                ..Default::default()
            },
            UnitRegistry::standard(),
        )
        .unwrap(),
        "{\"1\":\"999(42)\"}"
    );

    // Reject floats via FloatMode::Error, format readings as ASCII via FormatOptions
    assert!(to_json_with_options(
        &CborValue::Float(1.5),
        &ToJsonOptions { floats: FloatMode::Error, ..Default::default() },
        UnitRegistry::standard(),
    )
    .is_err());
    let reading_tag = Measurement::parse("(5 ±0.5) A").unwrap().to_tag();
    assert_eq!(
        to_json_with_options(
            &reading_tag,
            &ToJsonOptions {
                text: FormatOptions { ascii: true },
                ..Default::default()
            },
            UnitRegistry::standard(),
        )
        .unwrap(),
        "\"(5 +/-0.5) A\""
    );

    // Base64URL roundtrip
    let encoded = base64url_encode(b"Hello world!");
    assert_eq!(base64url_decode(&encoded).unwrap(), b"Hello world!");
    assert!(base64url_decode("abcde").is_err());
}
