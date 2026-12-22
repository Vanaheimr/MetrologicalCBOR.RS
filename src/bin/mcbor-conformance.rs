//! Protocol v1 conformance adapter for MetrologicalCBOR.RS.
//!
//! No expected output fields are read here.

use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process;

use metrological_cbor::cbor::{
    decode, decode_with_options, encode, from_hex, to_hex_upper, CborValue, DecodeLimits,
};
use metrological_cbor::errors::Result as McborResult;
use metrological_cbor::json::{
    from_json, from_json_value, from_json_with_options, to_json, to_json_string,
    to_json_with_options, ReadingMode, ToJsonOptions,
};
use metrological_cbor::model::{canonical, Measurement};
use metrological_cbor::registry::UnitRegistry;
use metrological_cbor::sha256::sha256_hex;
use metrological_cbor::text::{parse_tag, render_tag};

enum Observation {
    JsonLimit,
    Ok(Vec<(&'static str, String)>),
    Rejected {
        phase: &'static str,
        message: String,
    },
    Error {
        message: String,
    },
}

impl Observation {
    fn ok() -> Self {
        Self::Ok(Vec::new())
    }

    fn ok_hex(data: &[u8]) -> Self {
        Self::Ok(vec![("hex", to_hex_upper(data))])
    }

    fn ok_text(text: String) -> Self {
        Self::Ok(vec![("text", text)])
    }

    fn ok_json(json: String) -> Self {
        Self::Ok(vec![("json", json)])
    }

    fn to_json_fragment(&self) -> String {
        match self {
            Observation::Ok(fields) => {
                let mut out = String::from("{\"status\":\"ok\"");
                for (k, v) in fields {
                    out.push(',');
                    out.push_str(&to_json_string(k));
                    out.push(':');
                    out.push_str(&to_json_string(v));
                }
                out.push('}');
                out
            }
            Observation::JsonLimit => {
                r#"{"status":"rejected","phase":"toJson","code":"ERR_JSON_LIMIT_EXCEEDED","message":"JSON output limit exceeded"}"#.to_string()
            }
            Observation::Rejected { phase, message } => format!(
                "{{\"status\":\"rejected\",\"phase\":{},\"message\":{}}}",
                to_json_string(phase),
                to_json_string(message)
            ),
            Observation::Error { message } => format!(
                "{{\"status\":\"error\",\"message\":{}}}",
                to_json_string(message)
            ),
        }
    }
}

fn check<T, R, A>(
    phase: &'static str,
    read: R,
    accepted: A,
) -> std::result::Result<Observation, String>
where
    R: FnOnce() -> McborResult<T>,
    A: FnOnce(T) -> std::result::Result<Observation, String>,
{
    match read() {
        Ok(value) => accepted(value),
        Err(err) => Ok(Observation::Rejected {
            phase,
            message: err.to_string(),
        }),
    }
}

fn parse_text(text: &str) -> std::result::Result<Observation, String> {
    let reg = UnitRegistry::standard();
    check(
        "parse",
        || parse_tag(text, reg),
        |value| {
            let bytes = encode(&value).map_err(|e| e.to_string())?;
            Ok(Observation::ok_hex(&bytes))
        },
    )
}

fn convert_json(text: &str, mode: ReadingMode) -> std::result::Result<Observation, String> {
    let reg = UnitRegistry::standard();
    check(
        "toCbor",
        || from_json_with_options(text, mode, &DecodeLimits::DEFAULT, reg),
        |bytes| Ok(Observation::ok_hex(&bytes)),
    )
}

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

fn observe(
    suite: &str,
    case: &[(CborValue, CborValue)],
) -> std::result::Result<Vec<(String, Observation)>, String> {
    let reg = UnitRegistry::standard();
    let mut results: Vec<(String, Observation)> = Vec::new();

    match suite {
        "values" | "coverage-factors" => {
            let hex = map_str(case, "hex").ok_or("missing hex")?;
            let data = from_hex(hex)?;
            let decoded = decode_with_options(&data, &DecodeLimits::DEFAULT, true)
                .map_err(|e| e.to_string())?;
            let reading = canonical(&decoded, reg).map_err(|e| e.to_string())?;
            let reencoded = encode(&reading).map_err(|e| e.to_string())?;
            let formatted = render_tag(&reading, reg).map_err(|e| e.to_string())?;
            results.push(("decode".to_string(), Observation::ok()));
            results.push(("reencode".to_string(), Observation::ok_hex(&reencoded)));
            results.push(("format".to_string(), Observation::ok_text(formatted)));
            if let Some(text) = map_str(case, "text") {
                results.push(("parse".to_string(), parse_text(text)?));
            }
            if let Some(CborValue::Array(parse_texts)) = map_get(case, "parseTexts") {
                for (i, entry) in parse_texts.iter().enumerate() {
                    let CborValue::Map(entry_map) = entry else {
                        return Err("invalid parseTexts entry".to_string());
                    };
                    let text = map_str(entry_map, "text").ok_or("missing parseTexts text")?;
                    results.push((format!("parse:{i}"), parse_text(text)?));
                }
            }
        }
        "values-invalid" => {
            if let Some(hex) = map_str(case, "hex") {
                let data = from_hex(hex)?;
                let obs = check(
                    "decode",
                    || {
                        let decoded = decode_with_options(&data, &DecodeLimits::DEFAULT, true)?;
                        canonical(&decoded, reg)
                    },
                    |_| Ok(Observation::ok()),
                )?;
                results.push(("decode".to_string(), obs));
            }
            if let Some(text) = map_str(case, "text") {
                results.push(("parse".to_string(), parse_text(text)?));
            }
        }
        "parse-texts" => {
            let text = map_str(case, "text").ok_or("missing text")?;
            results.push(("parse".to_string(), parse_text(text)?));
        }
        "default-encoding" => {
            let text = map_str(case, "text").ok_or("missing text")?;
            let tag = parse_tag(text, reg).map_err(|e| e.to_string())?;
            let bytes = encode(&tag).map_err(|e| e.to_string())?;
            results.push(("defaultEncoding".to_string(), Observation::ok_hex(&bytes)));
        }
        "cbor-robustness" => {
            let hex = map_str(case, "hex").ok_or("missing hex")?;
            let data = from_hex(hex)?;
            let obs = check(
                "decode",
                || decode(&data),
                |item| {
                    let bytes = encode(&item).map_err(|e| e.to_string())?;
                    Ok(Observation::ok_hex(&bytes))
                },
            )?;
            results.push(("decode".to_string(), obs));
        }
        "default-readings" => {
            let json = map_str(case, "json").ok_or("missing json")?;
            let bytes = from_json(json).map_err(|e| e.to_string())?;
            results.push(("defaultReadings".to_string(), Observation::ok_hex(&bytes)));
        }
        "json-to-cbor" => {
            let json = map_str(case, "json").ok_or("missing json")?;
            results.push(("toCbor".to_string(), convert_json(json, ReadingMode::Auto)?));
        }
        "json-limits" => {
            let data = from_hex(map_str(case, "cborHex").ok_or("missing cborHex")?)?;
            let item = decode(&data).map_err(|e| e.to_string())?;
            let Some(CborValue::Int(n)) = map_get(case, "maxOutputLength") else {
                return Err("missing maxOutputLength".into());
            };
            let options = ToJsonOptions {
                max_output_length: n
                    .to_u64()
                    .and_then(|v| usize::try_from(v).ok())
                    .ok_or("invalid maxOutputLength")?,
                ..Default::default()
            };
            let obs = match to_json_with_options(&item, &options, reg) {
                Ok(text) => Observation::ok_json(text),
                Err(e) if e.code == metrological_cbor::ErrorCode::JsonLimit => {
                    Observation::JsonLimit
                }
                Err(e) => return Err(e.to_string()),
            };
            results.push(("toJson".to_string(), obs));
        }
        "documents" | "json-tags" | "json-escapes" => {
            if suite == "json-escapes" && map_str(case, "direction") == Some("read") {
                let json = map_str(case, "json").ok_or("missing json")?;
                results.push(("toCbor".to_string(), convert_json(json, ReadingMode::Auto)?));
            } else {
                let hex = map_str(case, "cborHex").ok_or("missing cborHex")?;
                let data = from_hex(hex)?;
                let mut produced_json: Option<String> = None;
                let obs = check(
                    "toJson",
                    || {
                        let item = decode(&data)?;
                        to_json(&item)
                    },
                    |text| {
                        produced_json = Some(text.clone());
                        Ok(Observation::ok_json(text))
                    },
                )?;
                results.push(("toJson".to_string(), obs));
                if let Some(json_text) = produced_json {
                    results.push((
                        "roundtrip".to_string(),
                        convert_json(&json_text, ReadingMode::Auto)?,
                    ));
                }
            }
        }
        other => return Err(format!("unsupported suite {other}")),
    }

    Ok(results)
}

fn run_private_units() -> std::result::Result<(), String> {
    let std_reg = UnitRegistry::standard();
    for (id, symbol) in [(32768u16, "pulse"), (65535u16, "tick")] {
        let reg = std_reg
            .register(id, symbol, &[])
            .map_err(|e| e.to_string())?;
        if reg.register(id, symbol, &[]).is_ok() {
            return Err("duplicate registration succeeded".to_string());
        }
        let wire = Measurement::from_json_with_options(
            &format!("\"5 {symbol}\""),
            &DecodeLimits::DEFAULT,
            &reg,
        )
        .map_err(|e| e.to_string())?
        .to_cbor()
        .map_err(|e| e.to_string())?;
        if Measurement::from_cbor(&wire).is_ok() {
            return Err("default registry decoded private unit".to_string());
        }
        let decoded =
            Measurement::from_cbor_with_options(&wire, &DecodeLimits::DEFAULT, true, &reg)
                .map_err(|e| e.to_string())?;
        if decoded.to_text() != format!("5 {symbol}") {
            return Err(format!("unexpected text: {}", decoded.to_text()));
        }
        println!("{}", to_hex_upper(&wire));
    }
    Ok(())
}

fn harness_limits() -> DecodeLimits {
    DecodeLimits {
        max_depth: 128,
        max_items: usize::MAX,
        max_string_bytes: usize::MAX,
        max_array_items: usize::MAX,
        max_map_pairs: usize::MAX,
        max_bignum_bytes: 416,
        max_input_bytes: None,
    }
}

fn run_conformance(output: PathBuf, inputs: Vec<PathBuf>) -> std::result::Result<(), String> {
    let limits = harness_limits();
    let std_reg = UnitRegistry::standard();
    let mut hashes: Vec<String> = Vec::with_capacity(inputs.len());
    let mut results: Vec<(String, Vec<(String, Observation)>)> = Vec::new();
    let mut seen_keys: BTreeSet<String> = BTreeSet::new();

    for path in &inputs {
        let raw = fs::read(path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
        hashes.push(sha256_hex(&raw));
        let text = std::str::from_utf8(&raw)
            .map_err(|e| format!("invalid UTF-8 in {}: {e}", path.display()))?;
        let doc = from_json_value(text, ReadingMode::None, &limits, std_reg)
            .map_err(|e| format!("failed to parse {}: {e}", path.display()))?;
        let CborValue::Map(doc_map) = doc else {
            return Err(format!("expected JSON object in {}", path.display()));
        };
        let suite = map_str(&doc_map, "suite")
            .ok_or_else(|| format!("missing suite in {}", path.display()))?;
        let Some(CborValue::Array(cases)) = map_get(&doc_map, "cases") else {
            return Err(format!("missing cases in {}", path.display()));
        };

        for case in cases {
            let CborValue::Map(case_map) = case else {
                return Err("expected case object".to_string());
            };
            let id = map_str(case_map, "id").ok_or("missing case id")?;
            let key = format!("{suite}:{id}");
            if !seen_keys.insert(key.clone()) {
                return Err(format!("duplicate {key}"));
            }
            let obs = match observe(suite, case_map) {
                Ok(checks) => checks,
                Err(msg) => vec![("runner".to_string(), Observation::Error { message: msg })],
            };
            results.push((key, obs));
        }
    }

    let mut out = String::with_capacity(4096);
    out.push_str("{\n");
    out.push_str("  \"protocolVersion\": 1,\n");
    out.push_str("  \"runner\": \"rust\",\n");
    out.push_str("  \"implementation\": \"Rust mCBOR\",\n");
    out.push_str(&format!(
        "  \"version\": {},\n",
        to_json_string(env!("CARGO_PKG_VERSION"))
    ));
    out.push_str(&format!(
        "  \"runtime\": {},\n",
        to_json_string(env!("MCBOR_RUSTC_VERSION"))
    ));
    out.push_str("  \"inputSha256\": [");
    for (i, h) in hashes.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(&to_json_string(h));
    }
    out.push_str("],\n");
    out.push_str("  \"results\": {\n");
    for (i, (key, checks)) in results.iter().enumerate() {
        if i > 0 {
            out.push_str(",\n");
        }
        out.push_str("    ");
        out.push_str(&to_json_string(key));
        out.push_str(": {");
        for (j, (name, obs)) in checks.iter().enumerate() {
            if j > 0 {
                out.push_str(", ");
            }
            out.push_str(&to_json_string(name));
            out.push_str(": ");
            out.push_str(&obs.to_json_fragment());
        }
        out.push('}');
    }
    out.push_str("\n  }\n}\n");

    fs::write(&output, out.as_bytes())
        .map_err(|e| format!("failed to write {}: {e}", output.display()))?;
    Ok(())
}

#[cfg(windows)]
fn peak_working_set_bytes() -> Option<u64> {
    #[repr(C)]
    struct ProcessMemoryCounters {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> *mut core::ffi::c_void;
        fn K32GetProcessMemoryInfo(
            process: *mut core::ffi::c_void,
            ppsmem_counters: *mut ProcessMemoryCounters,
            cb: u32,
        ) -> i32;
    }

    let mut counters = ProcessMemoryCounters {
        cb: std::mem::size_of::<ProcessMemoryCounters>() as u32,
        page_fault_count: 0,
        peak_working_set_size: 0,
        working_set_size: 0,
        quota_peak_paged_pool_usage: 0,
        quota_paged_pool_usage: 0,
        quota_peak_non_paged_pool_usage: 0,
        quota_non_paged_pool_usage: 0,
        pagefile_usage: 0,
        peak_pagefile_usage: 0,
    };
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) };
    if ok != 0 {
        Some(counters.peak_working_set_size as u64)
    } else {
        None
    }
}

#[cfg(unix)]
fn peak_working_set_bytes() -> Option<u64> {
    #[repr(C)]
    struct TimeVal {
        tv_sec: isize,
        tv_usec: isize,
    }

    #[repr(C)]
    struct RUsage {
        ru_utime: TimeVal,
        ru_stime: TimeVal,
        ru_maxrss: isize,
        _rest: [isize; 13],
    }

    extern "C" {
        fn getrusage(who: i32, usage: *mut RUsage) -> i32;
    }

    const RUSAGE_SELF: i32 = 0;
    let mut usage = std::mem::MaybeUninit::<RUsage>::zeroed();
    let res = unsafe { getrusage(RUSAGE_SELF, usage.as_mut_ptr()) };
    if res == 0 {
        let usage = unsafe { usage.assume_init() };
        let rss = usage.ru_maxrss as u64;
        #[cfg(target_os = "macos")]
        {
            Some(rss)
        }
        #[cfg(not(target_os = "macos"))]
        {
            Some(rss.saturating_mul(1024))
        }
    } else {
        None
    }
}

#[cfg(not(any(windows, unix)))]
fn peak_working_set_bytes() -> Option<u64> {
    None
}

fn write_peak_file() {
    if let Ok(path) = env::var("MCBOR_PEAK_FILE") {
        if !path.is_empty() {
            if let Some(peak) = peak_working_set_bytes() {
                let _ = fs::write(path, peak.to_string());
            }
        }
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.len() == 1 && args[0] == "--private-units" {
        if let Err(err) = run_private_units() {
            eprintln!("{err}");
            process::exit(1);
        }
        return;
    }

    let mut idx = 0;
    if args.get(idx).map(|s| s.as_str()) == Some("--protocol") {
        if args.get(idx + 1).map(|s| s.as_str()) != Some("1") {
            eprintln!("Unsupported runner protocol");
            process::exit(2);
        }
        idx += 2;
    }

    if args.len() < idx + 2 {
        eprintln!("Usage: mcbor-conformance [--protocol 1] <output.json> <vector.json> [more...]");
        process::exit(2);
    }

    let output = PathBuf::from(&args[idx]);
    let inputs: Vec<PathBuf> = args[idx + 1..].iter().map(PathBuf::from).collect();

    if let Err(err) = run_conformance(output, inputs) {
        eprintln!("{err}");
        process::exit(1);
    }

    write_peak_file();
}
