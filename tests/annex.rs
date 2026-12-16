//! Verifies the published specification test-vectors annex (when MCBOR_VECTORS is set)
//! and deterministic generated round-trip cases.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use metrological_cbor::cbor::{
    decode, decode_with_options, encode, from_hex, to_hex_upper, CborValue, DecodeLimits,
};
use metrological_cbor::json::{
    from_json_value, from_json_with_options, to_json, ReadingMode,
};
use metrological_cbor::model::{canonical, Measurement};
use metrological_cbor::registry::UnitRegistry;
use metrological_cbor::text::{parse_tag, render_tag};
use metrological_cbor::{Decimal, Distribution, Prefix, Uncertainty, Unit};

fn map_get<'a>(entries: &'a [(CborValue, CborValue)], key: &str) -> Option<&'a CborValue> {
    for (k, v) in entries {
        if let CborValue::Text(s) = k {
            if s == key {
                return Some(v);
            }
        }
    }
    None
}

fn map_str<'a>(entries: &'a [(CborValue, CborValue)], key: &str) -> Option<&'a str> {
    match map_get(entries, key) {
        Some(CborValue::Text(s)) => Some(s.as_str()),
        _ => None,
    }
}

fn map_bool(entries: &[(CborValue, CborValue)], key: &str) -> Option<bool> {
    match map_get(entries, key) {
        Some(CborValue::Bool(b)) => Some(*b),
        _ => None,
    }
}

fn load_suite(dir: &Path, name: &str) -> Vec<Vec<(CborValue, CborValue)>> {
    let path = dir.join(format!("{name}.json"));
    let text = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
    let val = from_json_value(
        &text,
        ReadingMode::None,
        &DecodeLimits::DEFAULT,
        UnitRegistry::standard(),
    )
    .unwrap_or_else(|e| panic!("failed to parse {}: {e}", path.display()));
    let CborValue::Map(root) = val else {
        panic!("expected object in {}", path.display());
    };
    let Some(CborValue::Array(cases)) = map_get(&root, "cases") else {
        panic!("missing cases in {}", path.display());
    };
    cases
        .iter()
        .map(|c| match c {
            CborValue::Map(m) => m.clone(),
            _ => panic!("expected case object"),
        })
        .collect()
}

#[test]
fn published_specification_annex() {
    let Ok(dir_str) = env::var("MCBOR_VECTORS") else {
        eprintln!("MCBOR_VECTORS not set; skipping specification annex verification.");
        return;
    };
    let dir = PathBuf::from(dir_str);
    let reg = UnitRegistry::standard();

    // 1. values.json
    let values = load_suite(&dir, "values");
    assert!(!values.is_empty());
    for case in &values {
        let id = map_str(case, "id").unwrap();
        let hex = map_str(case, "hex").unwrap();
        let canonical_hex = map_str(case, "canonicalHex").unwrap_or(hex);
        let text = map_str(case, "text").unwrap();

        let bytes = from_hex(hex).unwrap();
        let decoded = decode_with_options(&bytes, &DecodeLimits::DEFAULT, true)
            .unwrap_or_else(|e| panic!("values:{id} decode failed: {e}"));
        let reading = canonical(&decoded, reg)
            .unwrap_or_else(|e| panic!("values:{id} canonical failed: {e}"));
        assert_eq!(
            to_hex_upper(&encode(&reading).unwrap()),
            canonical_hex,
            "values:{id} reencode mismatch"
        );
        assert_eq!(
            render_tag(&reading, reg).unwrap(),
            text,
            "values:{id} format mismatch"
        );
        let parsed = parse_tag(text, reg)
            .unwrap_or_else(|e| panic!("values:{id} parse failed: {e}"));
        assert_eq!(
            to_hex_upper(&encode(&parsed).unwrap()),
            canonical_hex,
            "values:{id} parse bytes mismatch"
        );

        let typed = Measurement::from_cbor(&bytes).unwrap();
        assert_eq!(typed.to_text(), text, "values:{id} typed text mismatch");
        assert_eq!(
            to_hex_upper(&typed.to_cbor().unwrap()),
            canonical_hex,
            "values:{id} typed reencode mismatch"
        );

        if let Some(CborValue::Array(pts)) = map_get(case, "parseTexts") {
            for entry in pts {
                let CborValue::Map(em) = entry else {
                    panic!("invalid parseTexts entry");
                };
                let pt = map_str(em, "text").unwrap();
                let expect = map_str(em, "expect").unwrap();
                let exp_hex = map_str(em, "hex").unwrap_or(canonical_hex);
                match expect {
                    "accept" => {
                        let p = parse_tag(pt, reg).unwrap_or_else(|e| {
                            panic!("values:{id} parseText {pt:?} failed: {e}")
                        });
                        assert_eq!(to_hex_upper(&encode(&p).unwrap()), exp_hex);
                    }
                    "reject" => {
                        assert!(
                            parse_tag(pt, reg).is_err(),
                            "values:{id} parseText {pt:?} must reject"
                        );
                    }
                    _ => {}
                }
            }
        }
    }

    // 2. values-invalid.json
    let invalid = load_suite(&dir, "values-invalid");
    assert!(!invalid.is_empty());
    for case in &invalid {
        let id = map_str(case, "id").unwrap();
        if map_str(case, "expect") == Some("survey") {
            continue;
        }
        if let Some(hex) = map_str(case, "hex") {
            let bytes = from_hex(hex).unwrap();
            assert!(
                Measurement::from_cbor(&bytes).is_err(),
                "values-invalid:{id} must reject CBOR"
            );
        }
        if let Some(text) = map_str(case, "text") {
            assert!(
                Measurement::parse(text).is_err(),
                "values-invalid:{id} must reject text"
            );
        }
    }

    // 3. documents.json
    let documents = load_suite(&dir, "documents");
    assert!(!documents.is_empty());
    for case in &documents {
        let id = map_str(case, "id").unwrap();
        let bytes = from_hex(map_str(case, "cborHex").unwrap()).unwrap();
        if map_bool(case, "expectToJsonError") == Some(true) {
            let res = decode(&bytes).and_then(|v| to_json(&v));
            assert!(res.is_err(), "documents:{id} must refuse toJson");
            continue;
        }
        let item = decode(&bytes).unwrap_or_else(|e| panic!("documents:{id} decode: {e}"));
        let json = to_json(&item).unwrap_or_else(|e| panic!("documents:{id} toJson: {e}"));
        if let Some(expected_json) = map_str(case, "json") {
            assert_eq!(json, expected_json, "documents:{id} json mismatch");
        }
        let rt = from_json_with_options(&json, ReadingMode::Auto, &DecodeLimits::DEFAULT, reg)
            .unwrap_or_else(|e| panic!("documents:{id} roundtrip: {e}"));
        if let Some(rt_hex) = map_str(case, "roundtripHex") {
            assert_eq!(to_hex_upper(&rt), rt_hex, "documents:{id} roundtripHex mismatch");
        } else if map_bool(case, "roundtrip") == Some(true) {
            assert_eq!(
                to_hex_upper(&rt),
                map_str(case, "cborHex").unwrap(),
                "documents:{id} roundtrip mismatch"
            );
        }
    }

    // 4. json-to-cbor.json
    let j2c = load_suite(&dir, "json-to-cbor");
    assert!(!j2c.is_empty());
    for case in &j2c {
        let id = map_str(case, "id").unwrap();
        let json = map_str(case, "json").unwrap();
        let expected_hex = map_str(case, "cborHex").unwrap();
        let bytes = from_json_with_options(json, ReadingMode::Auto, &DecodeLimits::DEFAULT, reg)
            .unwrap_or_else(|e| panic!("json-to-cbor:{id} failed: {e}"));
        assert_eq!(
            to_hex_upper(&bytes),
            expected_hex,
            "json-to-cbor:{id} mismatch"
        );
    }

    println!(
        "Verified specification annex: {} values, {} invalid, {} documents, {} json-to-cbor",
        values.len(),
        invalid.len(),
        documents.len(),
        j2c.len()
    );
}

struct SplitMix64(u64);

impl SplitMix64 {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[(self.next() as usize) % items.len()]
    }
}

#[test]
fn deterministic_generated_roundtrips() {
    let seed: u64 = env::var("MCBOR_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(44252);
    let count: usize = env::var("MCBOR_GENERATED_CASES")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(500);

    let mut rng = SplitMix64(seed);
    let prefixes = [
        Prefix::Nano,
        Prefix::Micro,
        Prefix::Milli,
        Prefix::None,
        Prefix::Kilo,
        Prefix::Mega,
    ];
    let dists = [
        Distribution::Normal,
        Distribution::Rectangular,
        Distribution::Triangular,
        Distribution::UShaped,
        Distribution::StudentT,
    ];
    let reg = UnitRegistry::standard();

    for i in 0..count {
        let sign = if (rng.next() & 1) == 0 { "" } else { "-" };
        let mag = (rng.next() % 1_000_000_000).to_string();
        let scale = (rng.next() % 5) as usize;
        let val_str = if scale == 0 {
            format!("{sign}{mag}")
        } else {
            let padded = format!("{mag:0>width$}", width = scale + 1);
            let split = padded.len() - scale;
            format!("{sign}{}.{}", &padded[..split], &padded[split..])
        };
        let value = Decimal::parse(&val_str).unwrap();
        let unit = *rng.pick(Unit::ALL);
        let prefix = *rng.pick(&prefixes);

        let uncertainty = if (rng.next() % 3) != 0 {
            let u_mag = Decimal::from_parts(
                ((rng.next() % 5000) as i64).into(),
                -((rng.next() % 4) as i32),
            )
            .unwrap();
            let k = match rng.next() % 4 {
                0 => None,
                1 => Some(Decimal::from_int(2).unwrap()),
                2 => Some(Decimal::parse("2.00").unwrap()),
                _ => Some(Decimal::parse("1.96").unwrap()),
            };
            let p = if (rng.next() & 1) == 0 {
                None
            } else {
                Some(Decimal::parse("0.95").unwrap())
            };
            let dist = if (rng.next() & 1) == 0 {
                None
            } else {
                Some(*rng.pick(&dists))
            };
            let dof = if (rng.next() & 1) == 0 {
                None
            } else {
                Some(Decimal::from_int(1 + (rng.next() % 200) as i64).unwrap())
            };
            Some(Uncertainty::new(u_mag, k, p, dist, dof).unwrap())
        } else {
            None
        };

        let m = Measurement::new(value, unit, prefix, uncertainty).unwrap();
        let cbor = m.to_cbor().unwrap();
        let decoded = Measurement::from_cbor(&cbor)
            .unwrap_or_else(|e| panic!("case {i} (seed {seed}) from_cbor failed: {e}"));
        assert_eq!(decoded, m, "case {i} CBOR roundtrip mismatch");

        let text = m.to_text();
        let parsed = Measurement::parse(&text)
            .unwrap_or_else(|e| panic!("case {i} (seed {seed}) parse {text:?} failed: {e}"));
        assert_eq!(parsed, m, "case {i} text roundtrip mismatch for {text:?}");

        let doc_json = format!(r#"{{"v":[true,null,{}]}}"#, m.to_json());
        let doc_cbor =
            from_json_with_options(&doc_json, ReadingMode::Auto, &DecodeLimits::DEFAULT, reg)
                .unwrap();
        let doc_back = to_json(&decode(&doc_cbor).unwrap()).unwrap();
        assert_eq!(doc_back, doc_json, "case {i} JSON document roundtrip mismatch");
    }
    println!("Verified {count} generated readings (seed {seed})");
}
