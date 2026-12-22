//! Exact CBOR <-> JSON text conversion (metrological-text.md §3) and RFC 6901 JSON Pointers.

use alloc::boxed::Box;
use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::bigint::BigInt;
use crate::cbor::{diagnostic, encode, to_hex_lower, CborValue, DecodeLimits};
use crate::decimal::{format_decimal_parts, parse_decimal_parts, MAX_DOCUMENT_EXPONENT};
use crate::errors::{Error, ErrorCode, Result};
use crate::model::{extract_wire_decimal_parts, METROLOGICAL_TAG};
use crate::registry::UnitRegistry;
use crate::text::{parse_tag, render_tag_with_options, FormatOptions};

/// 0001-01-01T00:00:00.000Z in milliseconds since 1970-01-01T00:00:00.000Z.
const FIRST_INSTANT_MS: i64 = -62_135_596_800_000;
/// 9999-12-31T23:59:59.999Z in milliseconds since 1970-01-01T00:00:00.000Z.
const LAST_INSTANT_MS: i64 = 253_402_300_799_999;

/// One segment of a JSON document path (object member name or array index).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum JsonPathSegment {
    Key(String),
    Index(usize),
}

/// Format a path as an RFC 6901 JSON Pointer (`""` for root, `"/a/0/b~1c"`).
pub fn to_json_pointer(path: &[JsonPathSegment]) -> String {
    if path.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    for seg in path {
        out.push('/');
        match seg {
            JsonPathSegment::Index(i) => {
                use core::fmt::Write;
                let _ = write!(out, "{i}");
            }
            JsonPathSegment::Key(k) => {
                for ch in k.chars() {
                    match ch {
                        '~' => out.push_str("~0"),
                        '/' => out.push_str("~1"),
                        c => out.push(c),
                    }
                }
            }
        }
    }
    out
}

/// Parse an RFC 6901 JSON Pointer into unescaped reference tokens.
pub fn parse_json_pointer(pointer: &str) -> Result<Vec<String>> {
    if pointer.is_empty() {
        return Ok(Vec::new());
    }
    let Some(rest) = pointer.strip_prefix('/') else {
        return Err(Error::new(
            ErrorCode::Json,
            "JSON Pointer must be empty or start with '/'",
        ));
    };
    let mut tokens = Vec::new();
    for raw in rest.split('/') {
        let mut token = String::with_capacity(raw.len());
        let mut chars = raw.chars();
        while let Some(ch) = chars.next() {
            if ch == '~' {
                match chars.next() {
                    Some('0') => token.push('~'),
                    Some('1') => token.push('/'),
                    _ => {
                        return Err(Error::new(
                            ErrorCode::Json,
                            "invalid escape sequence in JSON Pointer",
                        ));
                    }
                }
            } else {
                token.push(ch);
            }
        }
        tokens.push(token);
    }
    Ok(tokens)
}

/// Simple reading detection mode for JSON -> CBOR conversion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReadingMode {
    /// Default per metrological-text.md §3.2: examine no strings.
    #[default]
    None,
    /// Try every non-key JSON string against the metrological text grammar.
    Auto,
}

/// Policy controlling which JSON string values are converted to tag 44252 readings.
pub enum ReadingPolicy<'a> {
    /// Examine no strings (default per metrological-text.md §3.2).
    None,
    /// Try every non-key string; non-matching strings stay plain text.
    Auto,
    /// Convert strings at the listed RFC 6901 JSON Pointer paths (e.g. `"/energy"`, `"/items/0"`).
    ///
    /// Because the caller explicitly declared these paths to hold readings, an
    /// invalid reading string at a matching path returns an error instead of
    /// silently staying text.
    Pointers(&'a [&'a str]),
    /// Decide per `(string_value, json_pointer)` via a caller-supplied predicate.
    ///
    /// When the predicate returns `true`, parse failure is returned as an error.
    Predicate(&'a dyn Fn(&str, &str) -> bool),
}

impl From<ReadingMode> for ReadingPolicy<'static> {
    fn from(mode: ReadingMode) -> Self {
        match mode {
            ReadingMode::None => ReadingPolicy::None,
            ReadingMode::Auto => ReadingPolicy::Auto,
        }
    }
}

/// How CBOR byte strings are represented in JSON (metrological-text.md §3.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BytesEncoding {
    /// Unpadded Base64URL (RFC 4648 §5) — specification default.
    #[default]
    Base64Url,
    /// Standard padded Base64 (RFC 4648 §4).
    Base64,
    /// Lowercase hexadecimal.
    Hex,
    /// Reject byte strings.
    Error,
}

/// How non-text CBOR map keys are handled during CBOR -> JSON conversion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MapKeyMode {
    /// Reject non-text map keys (specification default).
    #[default]
    Error,
    /// Render non-text keys (`int`, `bool`, `null`, `bytes`) in RFC 8949 diagnostic notation.
    Stringify,
}

/// How binary floating-point numbers outside readings are handled during CBOR -> JSON conversion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FloatMode {
    /// Emit JSON numbers with a decimal point or exponent (e.g. `1.0`).
    #[default]
    Number,
    /// Reject binary floats.
    Error,
}

/// How CBOR tags outside the specification profile are handled during CBOR -> JSON conversion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UnknownTagMode {
    /// Reject unknown tags (specification default).
    #[default]
    Error,
    /// Render unknown tags as RFC 8949 §8 diagnostic notation strings.
    Diagnostic,
}

/// Configuration for CBOR -> JSON text conversion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToJsonOptions {
    pub bytes: BytesEncoding,
    pub map_keys: MapKeyMode,
    pub floats: FloatMode,
    pub unknown_tags: UnknownTagMode,
    pub text: FormatOptions,
    /// Maximum UTF-16 code units in the complete JSON text, including escapes.
    pub max_output_length: usize,
    pub max_depth: usize,
}

impl Default for ToJsonOptions {
    fn default() -> Self {
        Self {
            bytes: BytesEncoding::Base64Url,
            map_keys: MapKeyMode::Error,
            floats: FloatMode::Number,
            unknown_tags: UnknownTagMode::Error,
            text: FormatOptions::default(),
            max_output_length: 64 * 1024 * 1024,
            max_depth: DecodeLimits::DEFAULT.max_depth,
        }
    }
}

/// Convert a decoded CBOR data item into exact compact JSON text with default options.
pub fn to_json(item: &CborValue) -> Result<String> {
    let reg = UnitRegistry::new();
    to_json_with_options(item, &ToJsonOptions::default(), &reg)
}

/// Convert a decoded CBOR data item into exact compact JSON text using `registry`.
pub fn to_json_with_registry(item: &CborValue, registry: &UnitRegistry) -> Result<String> {
    to_json_with_options(item, &ToJsonOptions::default(), registry)
}

/// Convert a decoded CBOR data item into exact compact JSON text with full options.
pub fn to_json_with_options(
    item: &CborValue,
    options: &ToJsonOptions,
    registry: &UnitRegistry,
) -> Result<String> {
    let mut out = JsonOutput {
        text: String::new(),
        remaining: options.max_output_length,
    };
    write_json(item, options, registry, 0, &mut out)?;
    Ok(out.text)
}

// All branches, including escaped strings, write through one budget.
struct JsonOutput {
    text: String,
    remaining: usize,
}

impl core::fmt::Write for JsonOutput {
    fn write_str(&mut self, text: &str) -> core::fmt::Result {
        let units = if text.is_ascii() {
            text.len()
        } else {
            text.encode_utf16().count()
        };
        self.remaining = self.remaining.checked_sub(units).ok_or(core::fmt::Error)?;
        self.text.push_str(text);
        Ok(())
    }
}

fn output_limit(_: core::fmt::Error) -> Error {
    Error::new(ErrorCode::JsonLimit, "JSON output limit exceeded")
}

fn write_json(
    item: &CborValue,
    options: &ToJsonOptions,
    registry: &UnitRegistry,
    depth: usize,
    out: &mut JsonOutput,
) -> Result<()> {
    use core::fmt::Write;
    if depth > options.max_depth {
        return Err(Error::new(ErrorCode::Depth, "JSON depth limit"));
    }
    match item {
        CborValue::Null => {
            out.write_str("null").map_err(output_limit)?;
            Ok(())
        }
        CborValue::Bool(b) => {
            out.write_str(if *b { "true" } else { "false" })
                .map_err(output_limit)?;
            Ok(())
        }
        CborValue::Int(n) => {
            out.write_str(&n.to_string()).map_err(output_limit)?;
            Ok(())
        }
        CborValue::Float(v) => {
            if options.floats == FloatMode::Error {
                return Err(Error::new(
                    ErrorCode::Json,
                    "binary float disallowed by options",
                ));
            }
            if !v.is_finite() {
                return Err(Error::new(ErrorCode::Json, "non-finite float"));
            }
            if v.to_bits() == (-0.0f64).to_bits() {
                out.write_str("-0.0").map_err(output_limit)?;
                return Ok(());
            }
            let s = v.to_string();
            out.write_str(&s).map_err(output_limit)?;
            if !s.contains('.') && !s.contains('e') && !s.contains('E') {
                out.write_str(".0").map_err(output_limit)?;
            }
            Ok(())
        }
        CborValue::Text(s) => {
            write_escaped(s, out).map_err(output_limit)?;
            Ok(())
        }
        CborValue::Bytes(b) => match options.bytes {
            BytesEncoding::Base64Url => {
                write_escaped(&base64url_encode(b), out).map_err(output_limit)?;
                Ok(())
            }
            BytesEncoding::Base64 => {
                write_escaped(&base64_encode(b), out).map_err(output_limit)?;
                Ok(())
            }
            BytesEncoding::Hex => {
                write_escaped(&to_hex_lower(b), out).map_err(output_limit)?;
                Ok(())
            }
            BytesEncoding::Error => Err(Error::new(
                ErrorCode::Json,
                "byte string disallowed by options",
            )),
        },
        CborValue::Array(items) => {
            out.write_char('[').map_err(output_limit)?;
            for (i, v) in items.iter().enumerate() {
                if i > 0 {
                    out.write_char(',').map_err(output_limit)?;
                }
                write_json(v, options, registry, depth + 1, out)?;
            }
            out.write_char(']').map_err(output_limit)?;
            Ok(())
        }
        CborValue::Map(entries) => {
            out.write_char('{').map_err(output_limit)?;
            let mut seen: BTreeSet<String> = BTreeSet::new();
            for (i, (k, v)) in entries.iter().enumerate() {
                let key_str = map_key_text(k, options.map_keys)?;
                if !seen.insert(key_str.clone()) {
                    return Err(Error::new(ErrorCode::DuplicateKey, "duplicate JSON key"));
                }
                if i > 0 {
                    out.write_char(',').map_err(output_limit)?;
                }
                write_escaped(&key_str, out).map_err(output_limit)?;
                out.write_char(':').map_err(output_limit)?;
                write_json(v, options, registry, depth + 1, out)?;
            }
            out.write_char('}').map_err(output_limit)?;
            Ok(())
        }
        CborValue::Tag(tag, inner) => match *tag {
            4 => {
                let (coeff, exp) = extract_wire_decimal_parts(item, true)?;
                out.write_str(&format_decimal_parts(&coeff, exp))
                    .map_err(output_limit)?;
                Ok(())
            }
            METROLOGICAL_TAG => {
                let text = render_tag_with_options(item, registry, options.text)?;
                write_escaped(&text, out).map_err(output_limit)?;
                Ok(())
            }
            55799 => write_json(inner, options, registry, depth + 1, out),
            1 => {
                let iso = format_epoch(inner)?;
                write_escaped(&iso, out).map_err(output_limit)?;
                Ok(())
            }
            37 => {
                let CborValue::Bytes(b) = inner.as_ref() else {
                    return Err(Error::new(ErrorCode::Json, "unsupported tag"));
                };
                if b.len() != 16 {
                    return Err(Error::new(ErrorCode::Json, "unsupported tag"));
                }
                write_escaped(&format_uuid(b), out).map_err(output_limit)?;
                Ok(())
            }
            0 | 32 | 33 | 34 | 36 => {
                let CborValue::Text(s) = inner.as_ref() else {
                    return Err(Error::new(ErrorCode::Json, "unsupported tag"));
                };
                write_escaped(s, out).map_err(output_limit)?;
                Ok(())
            }
            _ => match options.unknown_tags {
                UnknownTagMode::Error => Err(Error::new(ErrorCode::Json, "unsupported tag")),
                UnknownTagMode::Diagnostic => {
                    write_escaped(&diagnostic(item), out).map_err(output_limit)?;
                    Ok(())
                }
            },
        },
        CborValue::Undefined | CborValue::Simple(_) => {
            Err(Error::new(ErrorCode::Json, "unsupported CBOR simple value"))
        }
    }
}

fn map_key_text(key: &CborValue, mode: MapKeyMode) -> Result<String> {
    if let CborValue::Text(s) = key {
        return Ok(s.clone());
    }
    if mode == MapKeyMode::Error {
        return Err(Error::new(ErrorCode::Json, "non-text JSON key"));
    }
    match key {
        CborValue::Int(n) => Ok(n.to_string()),
        CborValue::Bool(b) => Ok(if *b { "true" } else { "false" }.to_string()),
        CborValue::Null => Ok("null".to_string()),
        CborValue::Bytes(b) => Ok(format!("h'{}'", to_hex_lower(b))),
        _ => Err(Error::new(ErrorCode::Json, "non-text JSON key")),
    }
}

/// Format a string as a JSON string literal with minimal RFC 8259 §7 escaping.
pub fn to_json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    write_json_string(s, &mut out);
    out
}

pub(crate) fn write_json_string(s: &str, out: &mut String) {
    write_escaped(s, out).expect("writing to a String is infallible");
}

fn write_escaped(s: &str, out: &mut impl core::fmt::Write) -> core::fmt::Result {
    out.write_char('"')?;
    for ch in s.chars() {
        match ch {
            '"' => out.write_str("\\\""),
            '\\' => out.write_str("\\\\"),
            '\u{0008}' => out.write_str("\\b"),
            '\u{000C}' => out.write_str("\\f"),
            '\n' => out.write_str("\\n"),
            '\r' => out.write_str("\\r"),
            '\t' => out.write_str("\\t"),
            c if (c as u32) < 0x20 => {
                write!(out, "\\u{:04x}", c as u32)
            }
            c => out.write_char(c),
        }?;
    }
    out.write_char('"')
}

/// Round a non-negative finite `f64` (< 2^64) to nearest integer, halves away from zero (`no_std`).
fn round_non_neg_half_away(x: f64) -> i128 {
    // IEEE 754 binary64 values >= 2^52 have no fractional part.
    if x >= 4_503_599_627_370_496.0 {
        return x as i128;
    }
    let truncated = x as u64;
    let mut res = truncated as i128;
    if x - (truncated as f64) >= 0.5 {
        res += 1;
    }
    res
}

fn format_epoch(inner: &CborValue) -> Result<String> {
    let millis: i64 = match inner {
        CborValue::Int(n) => {
            let secs = n
                .to_i64()
                .ok_or_else(|| Error::new(ErrorCode::Json, "epoch outside supported range"))?;
            let ms = (secs as i128) * 1000;
            if !(FIRST_INSTANT_MS as i128..=LAST_INSTANT_MS as i128).contains(&ms) {
                return Err(Error::new(ErrorCode::Json, "epoch outside supported range"));
            }
            ms as i64
        }
        CborValue::Float(s) => {
            if !s.is_finite() || *s < -62_135_596_801.0 || *s > 253_402_300_800.0 {
                return Err(Error::new(ErrorCode::Json, "epoch outside supported range"));
            }
            let scaled = (if *s < 0.0 { -*s } else { *s }) * 1_000_000.0;
            let micros = round_non_neg_half_away(scaled);
            let signed_micros = if *s < 0.0 { -micros } else { micros };
            let ms = signed_micros.div_euclid(1000);
            if !(FIRST_INSTANT_MS as i128..=LAST_INSTANT_MS as i128).contains(&ms) {
                return Err(Error::new(ErrorCode::Json, "epoch outside supported range"));
            }
            ms as i64
        }
        _ => return Err(Error::new(ErrorCode::Json, "unsupported tag")),
    };

    let total_secs = millis.div_euclid(1000);
    let ms = millis.rem_euclid(1000) as u32;
    let days = total_secs.div_euclid(86_400);
    let sec_of_day = total_secs.rem_euclid(86_400) as u32;
    let hour = sec_of_day / 3600;
    let minute = (sec_of_day % 3600) / 60;
    let second = sec_of_day % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if month <= 2 { 1 } else { 0 };

    Ok(format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{ms:03}Z"
    ))
}

fn format_uuid(b: &[u8]) -> String {
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}

/// Encode bytes as unpadded Base64URL (RFC 4648 Section 5).
pub fn base64url_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((bytes.len() * 4).div_ceil(3));
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        }
    }
    out
}

/// Decode an unpadded Base64URL string (RFC 4648 Section 5).
pub fn base64url_decode(text: &str) -> Result<Vec<u8>> {
    let bytes = text.as_bytes();
    if bytes.len() % 4 == 1 {
        return Err(Error::new(ErrorCode::Json, "invalid base64url length"));
    }
    let mut out = Vec::with_capacity((bytes.len() * 3) / 4);
    let mut held: u32 = 0;
    let mut bits: u32 = 0;
    for &b in bytes {
        let val = match b {
            b'A'..=b'Z' => (b - b'A') as u32,
            b'a'..=b'z' => (b - b'a' + 26) as u32,
            b'0'..=b'9' => (b - b'0' + 52) as u32,
            b'-' => 62,
            b'_' => 63,
            _ => return Err(Error::new(ErrorCode::Json, "invalid base64url character")),
        };
        held = (held << 6) | val;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((held >> bits) & 0xFF) as u8);
        }
    }
    if bits > 0 && (held & ((1 << bits) - 1)) != 0 {
        return Err(Error::new(
            ErrorCode::Json,
            "non-zero trailing base64url bits",
        ));
    }
    Ok(out)
}

/// Encode bytes as standard padded Base64 (RFC 4648 Section 4).
pub fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// Convert JSON text to deterministic CBOR bytes using default options
/// (`ReadingMode::None`, default limits, standard registry).
pub fn from_json(text: &str) -> Result<Vec<u8>> {
    let reg = UnitRegistry::new();
    from_json_with_options(text, ReadingMode::None, &DecodeLimits::DEFAULT, &reg)
}

/// Convert JSON text to deterministic CBOR bytes with explicit reading mode,
/// decode limits and unit registry.
pub fn from_json_with_options(
    text: &str,
    mode: ReadingMode,
    limits: &DecodeLimits,
    registry: &UnitRegistry,
) -> Result<Vec<u8>> {
    from_json_with_policy(text, mode.into(), limits, registry)
}

/// Convert JSON text to deterministic CBOR bytes using a full [`ReadingPolicy`]
/// (including RFC 6901 JSON Pointer paths or custom predicates).
pub fn from_json_with_policy(
    text: &str,
    policy: ReadingPolicy<'_>,
    limits: &DecodeLimits,
    registry: &UnitRegistry,
) -> Result<Vec<u8>> {
    let val = from_json_value_with_policy(text, policy, limits, registry)?;
    encode(&val)
}

/// Parse exact JSON text into a `CborValue` tree without passing numbers through `f64`.
pub fn from_json_value(
    text: &str,
    mode: ReadingMode,
    limits: &DecodeLimits,
    registry: &UnitRegistry,
) -> Result<CborValue> {
    from_json_value_with_policy(text, mode.into(), limits, registry)
}

/// Parse exact JSON text into a `CborValue` tree using a full [`ReadingPolicy`].
pub fn from_json_value_with_policy(
    text: &str,
    policy: ReadingPolicy<'_>,
    limits: &DecodeLimits,
    registry: &UnitRegistry,
) -> Result<CborValue> {
    if let Some(max_in) = limits.max_input_bytes {
        if text.len() > max_in {
            return Err(Error::new(ErrorCode::Input, "JSON input limit"));
        }
    }
    let pointer_set: Option<BTreeSet<&str>> = match policy {
        ReadingPolicy::Pointers(list) => {
            for &p in list {
                parse_json_pointer(p)?;
            }
            Some(list.iter().copied().collect())
        }
        _ => None,
    };
    let track_path = matches!(
        policy,
        ReadingPolicy::Pointers(_) | ReadingPolicy::Predicate(_)
    );
    let mut parser = JsonParser {
        bytes: text.as_bytes(),
        pos: 0,
        policy,
        pointer_set,
        track_path,
        path: Vec::new(),
        limits,
        registry,
        remaining: limits.max_items,
    };
    parser.skip_ws();
    let value = parser.parse_value(0, false)?;
    parser.skip_ws();
    if parser.pos != parser.bytes.len() {
        return Err(Error::new(ErrorCode::Json, "trailing JSON content"));
    }
    Ok(value)
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
    policy: ReadingPolicy<'a>,
    pointer_set: Option<BTreeSet<&'a str>>,
    track_path: bool,
    path: Vec<JsonPathSegment>,
    limits: &'a DecodeLimits,
    registry: &'a UnitRegistry,
    remaining: usize,
}

impl<'a> JsonParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len()
            && matches!(self.bytes[self.pos], b' ' | b'\t' | b'\r' | b'\n')
        {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn take_item_budget(&mut self, depth: usize) -> Result<()> {
        if depth > self.limits.max_depth {
            return Err(Error::new(ErrorCode::Depth, "JSON depth limit"));
        }
        if self.remaining == 0 {
            return Err(Error::new(ErrorCode::Items, "JSON item limit"));
        }
        self.remaining -= 1;
        Ok(())
    }

    fn parse_value(&mut self, depth: usize, is_key: bool) -> Result<CborValue> {
        self.take_item_budget(depth)?;
        let b = self
            .peek()
            .ok_or_else(|| Error::new(ErrorCode::Json, "unexpected end of JSON"))?;
        match b {
            b'"' => {
                let s = self.parse_string()?;
                if s.len() > self.limits.max_string_bytes {
                    return Err(Error::new(ErrorCode::String, "JSON string limit"));
                }
                if !is_key {
                    match self.policy {
                        ReadingPolicy::None => {}
                        ReadingPolicy::Auto => {
                            if let Ok(tag) = parse_tag(&s, self.registry) {
                                return Ok(tag);
                            }
                        }
                        ReadingPolicy::Pointers(_) => {
                            let ptr = to_json_pointer(&self.path);
                            if let Some(ref set) = self.pointer_set {
                                if set.contains(ptr.as_str()) {
                                    return parse_tag(&s, self.registry);
                                }
                            }
                        }
                        ReadingPolicy::Predicate(pred) => {
                            let ptr = to_json_pointer(&self.path);
                            if pred(&s, &ptr) {
                                return parse_tag(&s, self.registry);
                            }
                        }
                    }
                }
                Ok(CborValue::Text(s))
            }
            b'{' => self.parse_object(depth),
            b'[' => self.parse_array(depth),
            b't' => self.expect_literal(b"true", CborValue::Bool(true)),
            b'f' => self.expect_literal(b"false", CborValue::Bool(false)),
            b'n' => self.expect_literal(b"null", CborValue::Null),
            b'-' | b'0'..=b'9' => self.parse_number(),
            _ => Err(Error::new(ErrorCode::Json, "malformed JSON")),
        }
    }

    fn expect_literal(&mut self, lit: &[u8], val: CborValue) -> Result<CborValue> {
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Ok(val)
        } else {
            Err(Error::new(ErrorCode::Json, "malformed JSON"))
        }
    }

    fn parse_array(&mut self, depth: usize) -> Result<CborValue> {
        self.pos += 1; // '['
        self.skip_ws();
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(CborValue::Array(items));
        }
        loop {
            let idx = items.len();
            if idx >= self.limits.max_array_items {
                return Err(Error::new(ErrorCode::Array, "JSON array limit"));
            }
            if self.track_path {
                self.path.push(JsonPathSegment::Index(idx));
            }
            let item = self.parse_value(depth + 1, false);
            if self.track_path {
                self.path.pop();
            }
            items.push(item?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                    self.skip_ws();
                }
                Some(b']') => {
                    self.pos += 1;
                    return Ok(CborValue::Array(items));
                }
                _ => return Err(Error::new(ErrorCode::Json, "malformed JSON array")),
            }
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<CborValue> {
        self.pos += 1; // '{'
        self.skip_ws();
        let mut entries = Vec::new();
        let mut seen: BTreeSet<String> = BTreeSet::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(CborValue::Map(entries));
        }
        loop {
            if entries.len() >= self.limits.max_map_pairs {
                return Err(Error::new(ErrorCode::Map, "JSON map limit"));
            }
            if self.peek() != Some(b'"') {
                return Err(Error::new(ErrorCode::Json, "expected object key string"));
            }
            self.take_item_budget(depth + 1)?;
            let key = self.parse_string()?;
            if key.len() > self.limits.max_string_bytes {
                return Err(Error::new(ErrorCode::String, "JSON string limit"));
            }
            if !seen.insert(key.clone()) {
                return Err(Error::new(ErrorCode::DuplicateKey, "duplicate JSON key"));
            }
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(Error::new(ErrorCode::Json, "expected ':' in object"));
            }
            self.pos += 1;
            self.skip_ws();
            if self.track_path {
                self.path.push(JsonPathSegment::Key(key.clone()));
            }
            let val = self.parse_value(depth + 1, false);
            if self.track_path {
                self.path.pop();
            }
            entries.push((CborValue::Text(key), val?));
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                    self.skip_ws();
                }
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(CborValue::Map(entries));
                }
                _ => return Err(Error::new(ErrorCode::Json, "malformed JSON object")),
            }
        }
    }

    fn parse_string(&mut self) -> Result<String> {
        self.pos += 1; // opening '"'
        let mut out = String::new();
        let mut chunk_start = self.pos;

        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                if chunk_start < self.pos {
                    let s = core::str::from_utf8(&self.bytes[chunk_start..self.pos])
                        .map_err(|_| Error::new(ErrorCode::Utf8, "invalid UTF-8"))?;
                    out.push_str(s);
                }
                self.pos += 1;
                return Ok(out);
            }
            if b < 0x20 {
                return Err(Error::new(ErrorCode::Json, "unescaped control character"));
            }
            if b == b'\\' {
                if chunk_start < self.pos {
                    let s = core::str::from_utf8(&self.bytes[chunk_start..self.pos])
                        .map_err(|_| Error::new(ErrorCode::Utf8, "invalid UTF-8"))?;
                    out.push_str(s);
                }
                self.pos += 1;
                let esc = *self
                    .bytes
                    .get(self.pos)
                    .ok_or_else(|| Error::new(ErrorCode::Json, "unterminated escape"))?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let u1 = self.parse_hex4()?;
                        if (0xD800..=0xDBFF).contains(&u1) {
                            if self.bytes.get(self.pos..self.pos + 2) != Some(b"\\u") {
                                return Err(Error::new(ErrorCode::Utf8, "unpaired surrogate"));
                            }
                            self.pos += 2;
                            let u2 = self.parse_hex4()?;
                            if !(0xDC00..=0xDFFF).contains(&u2) {
                                return Err(Error::new(ErrorCode::Utf8, "unpaired surrogate"));
                            }
                            let cp =
                                0x10000 + (((u1 as u32) - 0xD800) << 10) + ((u2 as u32) - 0xDC00);
                            let ch = char::from_u32(cp)
                                .ok_or_else(|| Error::new(ErrorCode::Utf8, "invalid code point"))?;
                            out.push(ch);
                        } else if (0xDC00..=0xDFFF).contains(&u1) {
                            return Err(Error::new(ErrorCode::Utf8, "unpaired surrogate"));
                        } else {
                            let ch = char::from_u32(u1 as u32)
                                .ok_or_else(|| Error::new(ErrorCode::Utf8, "invalid code point"))?;
                            out.push(ch);
                        }
                    }
                    _ => return Err(Error::new(ErrorCode::Json, "unknown escape sequence")),
                }
                chunk_start = self.pos;
            } else {
                self.pos += 1;
            }
        }
        Err(Error::new(ErrorCode::Json, "unterminated string"))
    }

    fn parse_hex4(&mut self) -> Result<u16> {
        let slice = self
            .bytes
            .get(self.pos..self.pos + 4)
            .ok_or_else(|| Error::new(ErrorCode::Json, "truncated unicode escape"))?;
        self.pos += 4;
        let mut val: u16 = 0;
        for &b in slice {
            let d = match b {
                b'0'..=b'9' => (b - b'0') as u16,
                b'a'..=b'f' => (b - b'a' + 10) as u16,
                b'A'..=b'F' => (b - b'A' + 10) as u16,
                _ => return Err(Error::new(ErrorCode::Json, "invalid unicode escape")),
            };
            val = (val << 4) | d;
        }
        Ok(val)
    }

    fn parse_number(&mut self) -> Result<CborValue> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        let token = core::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| Error::new(ErrorCode::Json, "malformed JSON number"))?;
        let (coeff, exp) = parse_decimal_parts(token, MAX_DOCUMENT_EXPONENT, false)?;
        if exp < 0 {
            Ok(CborValue::Tag(
                4,
                Box::new(CborValue::Array(vec![
                    CborValue::Int(BigInt::from_i64(exp as i64)),
                    CborValue::Int(coeff),
                ])),
            ))
        } else {
            Ok(CborValue::Int(coeff))
        }
    }
}
