//! Exact CBOR <-> JSON text conversion (metrological-text.md §3).

use std::collections::HashSet;

use crate::bigint::BigInt;
use crate::cbor::{encode, CborValue, DecodeLimits};
use crate::decimal::{format_decimal_parts, parse_decimal_parts, MAX_DOCUMENT_EXPONENT};
use crate::errors::{Error, ErrorCode, Result};
use crate::model::{extract_wire_decimal_parts, METROLOGICAL_TAG};
use crate::registry::UnitRegistry;
use crate::text::{parse_tag, render_tag};

/// 0001-01-01T00:00:00.000Z in milliseconds since 1970-01-01T00:00:00.000Z.
const FIRST_INSTANT_MS: i64 = -62_135_596_800_000;
/// 9999-12-31T23:59:59.999Z in milliseconds since 1970-01-01T00:00:00.000Z.
const LAST_INSTANT_MS: i64 = 253_402_300_799_999;

/// Controls which JSON string values are parsed as Metrological CBOR readings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReadingMode {
    /// Default per metrological-text.md §3.2: examine no strings.
    #[default]
    None,
    /// Try every non-key JSON string against the metrological text grammar.
    Auto,
}

/// Convert a decoded CBOR data item into exact compact JSON text.
pub fn to_json(item: &CborValue) -> Result<String> {
    to_json_with_registry(item, UnitRegistry::standard())
}

/// Convert a decoded CBOR data item into exact compact JSON text using `registry`.
pub fn to_json_with_registry(item: &CborValue, registry: &UnitRegistry) -> Result<String> {
    let mut out = String::new();
    write_json(item, registry, 0, &mut out)?;
    Ok(out)
}

fn write_json(
    item: &CborValue,
    registry: &UnitRegistry,
    depth: usize,
    out: &mut String,
) -> Result<()> {
    if depth > DecodeLimits::DEFAULT.max_depth {
        return Err(Error::new(ErrorCode::Depth, "JSON depth limit"));
    }
    match item {
        CborValue::Null => {
            out.push_str("null");
            Ok(())
        }
        CborValue::Bool(b) => {
            out.push_str(if *b { "true" } else { "false" });
            Ok(())
        }
        CborValue::Int(n) => {
            out.push_str(&n.to_string());
            Ok(())
        }
        CborValue::Float(v) => {
            if !v.is_finite() {
                return Err(Error::new(ErrorCode::Json, "non-finite float"));
            }
            let s = v.to_string();
            out.push_str(&s);
            if !s.contains('.') && !s.contains('e') && !s.contains('E') {
                out.push_str(".0");
            }
            Ok(())
        }
        CborValue::Text(s) => {
            write_json_string(s, out);
            Ok(())
        }
        CborValue::Bytes(b) => {
            write_json_string(&base64url_encode_no_pad(b), out);
            Ok(())
        }
        CborValue::Array(items) => {
            out.push('[');
            for (i, v) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_json(v, registry, depth + 1, out)?;
            }
            out.push(']');
            Ok(())
        }
        CborValue::Map(entries) => {
            out.push('{');
            let mut seen = HashSet::with_capacity(entries.len());
            for (i, (k, v)) in entries.iter().enumerate() {
                let CborValue::Text(key_str) = k else {
                    return Err(Error::new(ErrorCode::Json, "non-text JSON key"));
                };
                if !seen.insert(key_str.as_str()) {
                    return Err(Error::new(ErrorCode::DuplicateKey, "duplicate JSON key"));
                }
                if i > 0 {
                    out.push(',');
                }
                write_json_string(key_str, out);
                out.push(':');
                write_json(v, registry, depth + 1, out)?;
            }
            out.push('}');
            Ok(())
        }
        CborValue::Tag(tag, inner) => match *tag {
            4 => {
                let (coeff, exp) = extract_wire_decimal_parts(item, true)?;
                out.push_str(&format_decimal_parts(&coeff, exp));
                Ok(())
            }
            METROLOGICAL_TAG => {
                let text = render_tag(item, registry)?;
                write_json_string(&text, out);
                Ok(())
            }
            55799 => write_json(inner, registry, depth + 1, out),
            1 => {
                let iso = format_epoch(inner)?;
                write_json_string(&iso, out);
                Ok(())
            }
            37 => {
                let CborValue::Bytes(b) = inner.as_ref() else {
                    return Err(Error::new(ErrorCode::Json, "unsupported tag"));
                };
                if b.len() != 16 {
                    return Err(Error::new(ErrorCode::Json, "unsupported tag"));
                }
                write_json_string(&format_uuid(b), out);
                Ok(())
            }
            0 | 32 | 33 | 34 | 36 => {
                let CborValue::Text(s) = inner.as_ref() else {
                    return Err(Error::new(ErrorCode::Json, "unsupported tag"));
                };
                write_json_string(s, out);
                Ok(())
            }
            _ => Err(Error::new(ErrorCode::Json, "unsupported tag")),
        },
        CborValue::Undefined | CborValue::Simple(_) => {
            Err(Error::new(ErrorCode::Json, "unsupported CBOR simple value"))
        }
    }
}

/// Format a string as a JSON string literal with minimal RFC 8259 §7 escaping.
pub fn to_json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    write_json_string(s, &mut out);
    out
}

pub(crate) fn write_json_string(s: &str, out: &mut String) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn format_epoch(inner: &CborValue) -> Result<String> {
    let millis: i64 = match inner {
        CborValue::Int(n) => {
            let secs = n
                .to_i64()
                .ok_or_else(|| Error::new(ErrorCode::Json, "epoch outside supported range"))?;
            let ms = (secs as i128) * 1000;
            if ms < FIRST_INSTANT_MS as i128 || ms > LAST_INSTANT_MS as i128 {
                return Err(Error::new(ErrorCode::Json, "epoch outside supported range"));
            }
            ms as i64
        }
        CborValue::Float(s) => {
            if !s.is_finite() || *s < -62_135_596_801.0 || *s > 253_402_300_800.0 {
                return Err(Error::new(ErrorCode::Json, "epoch outside supported range"));
            }
            let scaled = s.abs() * 1_000_000.0;
            let floored = scaled.floor();
            let mut micros = floored as i128;
            if scaled - floored >= 0.5 {
                micros += 1;
            }
            let signed_micros = if *s < 0.0 { -micros } else { micros };
            let ms = signed_micros.div_euclid(1000);
            if ms < FIRST_INSTANT_MS as i128 || ms > LAST_INSTANT_MS as i128 {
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

    // Howard Hinnant's exact civil-from-days algorithm (Gregorian proleptic).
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

fn base64url_encode_no_pad(bytes: &[u8]) -> String {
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

/// Convert JSON text to deterministic CBOR bytes using default options
/// (`ReadingMode::None`, default limits, standard registry).
pub fn from_json(text: &str) -> Result<Vec<u8>> {
    from_json_with_options(
        text,
        ReadingMode::None,
        &DecodeLimits::DEFAULT,
        UnitRegistry::standard(),
    )
}

/// Convert JSON text to deterministic CBOR bytes with explicit reading mode,
/// decode limits and unit registry.
pub fn from_json_with_options(
    text: &str,
    mode: ReadingMode,
    limits: &DecodeLimits,
    registry: &UnitRegistry,
) -> Result<Vec<u8>> {
    let val = from_json_value(text, mode, limits, registry)?;
    encode(&val)
}

/// Parse exact JSON text into a `CborValue` tree without passing numbers through `f64`.
pub fn from_json_value(
    text: &str,
    mode: ReadingMode,
    limits: &DecodeLimits,
    registry: &UnitRegistry,
) -> Result<CborValue> {
    if let Some(max_in) = limits.max_input_bytes {
        if text.len() > max_in {
            return Err(Error::new(ErrorCode::Input, "JSON input limit"));
        }
    }
    let mut parser = JsonParser {
        bytes: text.as_bytes(),
        pos: 0,
        mode,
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
    mode: ReadingMode,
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
                if self.mode == ReadingMode::Auto && !is_key {
                    if let Ok(tag) = parse_tag(&s, self.registry) {
                        return Ok(tag);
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
            if items.len() >= self.limits.max_array_items {
                return Err(Error::new(ErrorCode::Array, "JSON array limit"));
            }
            items.push(self.parse_value(depth + 1, false)?);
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
        let mut seen: HashSet<String> = HashSet::new();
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
            let val = self.parse_value(depth + 1, false)?;
            entries.push((CborValue::Text(key), val));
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
                    let s = std::str::from_utf8(&self.bytes[chunk_start..self.pos])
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
                    let s = std::str::from_utf8(&self.bytes[chunk_start..self.pos])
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
                            let cp = 0x10000 + (((u1 as u32) - 0xD800) << 10) + ((u2 as u32) - 0xDC00);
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
        let token = std::str::from_utf8(&self.bytes[start..self.pos])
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
