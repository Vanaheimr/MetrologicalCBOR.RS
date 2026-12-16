//! Bounded, deterministic CBOR encoder and decoder (RFC 8949).

use alloc::boxed::Box;
use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::bigint::BigInt;
use crate::decimal::Decimal;
use crate::errors::{Error, ErrorCode, Result};
use crate::json::write_json_string;

/// Inclusive resource bounds for CBOR and JSON decoding.
///
/// The root item has depth 0 and counts as 1 item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodeLimits {
    pub max_depth: usize,
    pub max_items: usize,
    pub max_string_bytes: usize,
    pub max_array_items: usize,
    pub max_map_pairs: usize,
    pub max_bignum_bytes: usize,
    pub max_input_bytes: Option<usize>,
}

impl Default for DecodeLimits {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl DecodeLimits {
    pub const DEFAULT: Self = Self {
        max_depth: 64,
        max_items: 1_000_000,
        max_string_bytes: 16 * 1024 * 1024,
        max_array_items: 1_000_000,
        max_map_pairs: 1_000_000,
        max_bignum_bytes: 416,
        max_input_bytes: None,
    };
}

/// Wire-level CBOR data item.
#[derive(Debug, Clone, PartialEq)]
pub enum CborValue {
    Int(BigInt),
    Bytes(Vec<u8>),
    Text(String),
    Array(Vec<CborValue>),
    Map(Vec<(CborValue, CborValue)>),
    Tag(u64, Box<CborValue>),
    Bool(bool),
    Null,
    Undefined,
    Simple(u8),
    Float(f64),
}

impl CborValue {
    /// Convert a `Decimal` into its canonical wire representation: an `Int`
    /// when `exponent == 0`, or `Tag(4, [exponent, coefficient])` when negative.
    pub fn from_decimal(dec: &Decimal) -> Self {
        if dec.exponent() == 0 {
            CborValue::Int(dec.coefficient().clone())
        } else {
            CborValue::Tag(
                4,
                Box::new(CborValue::Array(vec![
                    CborValue::Int(BigInt::from_i64(dec.exponent() as i64)),
                    CborValue::Int(dec.coefficient().clone()),
                ])),
            )
        }
    }
}

/// Encode a `CborValue` using RFC 8949 Core Deterministic Encoding.
pub fn encode(value: &CborValue) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(32);
    encode_into(value, &mut out)?;
    Ok(out)
}

fn write_head(major: u8, arg: u64, out: &mut Vec<u8>) {
    let prefix = major << 5;
    if arg < 24 {
        out.push(prefix | (arg as u8));
    } else if arg <= u8::MAX as u64 {
        out.push(prefix | 24);
        out.push(arg as u8);
    } else if arg <= u16::MAX as u64 {
        out.push(prefix | 25);
        out.extend_from_slice(&(arg as u16).to_be_bytes());
    } else if arg <= u32::MAX as u64 {
        out.push(prefix | 26);
        out.extend_from_slice(&(arg as u32).to_be_bytes());
    } else {
        out.push(prefix | 27);
        out.extend_from_slice(&arg.to_be_bytes());
    }
}

fn encode_int(n: &BigInt, out: &mut Vec<u8>) -> Result<()> {
    if !n.is_negative() {
        if let Some(u) = n.to_u64() {
            write_head(0, u, out);
            return Ok(());
        }
        let bytes = n.to_be_bytes_unsigned();
        if bytes.len() > DecodeLimits::DEFAULT.max_bignum_bytes {
            return Err(Error::new(ErrorCode::Bignum, "bignum limit"));
        }
        write_head(6, 2, out);
        write_head(2, bytes.len() as u64, out);
        out.extend_from_slice(&bytes);
        Ok(())
    } else {
        let mag = n.cbor_neg_magnitude();
        if let Some(u) = mag.to_u64() {
            write_head(1, u, out);
            return Ok(());
        }
        let bytes = mag.to_be_bytes_unsigned();
        if bytes.len() > DecodeLimits::DEFAULT.max_bignum_bytes {
            return Err(Error::new(ErrorCode::Bignum, "bignum limit"));
        }
        write_head(6, 3, out);
        write_head(2, bytes.len() as u64, out);
        out.extend_from_slice(&bytes);
        Ok(())
    }
}

fn encode_float_preferred(val: f64, out: &mut Vec<u8>) {
    if val.is_nan() {
        out.extend_from_slice(&[0xF9, 0x7E, 0x00]);
        return;
    }
    if let Some(h) = try_encode_f16(val) {
        out.push(0xF9);
        out.extend_from_slice(&h.to_be_bytes());
        return;
    }
    let f32_val = val as f32;
    if (f32_val as f64).to_bits() == val.to_bits() {
        out.push(0xFA);
        out.extend_from_slice(&f32_val.to_be_bytes());
        return;
    }
    out.push(0xFB);
    out.extend_from_slice(&val.to_be_bytes());
}

fn encode_into(value: &CborValue, out: &mut Vec<u8>) -> Result<()> {
    match value {
        CborValue::Int(n) => encode_int(n, out),
        CborValue::Bytes(b) => {
            write_head(2, b.len() as u64, out);
            out.extend_from_slice(b);
            Ok(())
        }
        CborValue::Text(s) => {
            write_head(3, s.len() as u64, out);
            out.extend_from_slice(s.as_bytes());
            Ok(())
        }
        CborValue::Array(items) => {
            write_head(4, items.len() as u64, out);
            for item in items {
                encode_into(item, out)?;
            }
            Ok(())
        }
        CborValue::Map(entries) => {
            let mut encoded_pairs: Vec<(Vec<u8>, Vec<u8>)> = Vec::with_capacity(entries.len());
            for (k, v) in entries {
                let mut kb = Vec::new();
                encode_into(k, &mut kb)?;
                let mut vb = Vec::new();
                encode_into(v, &mut vb)?;
                encoded_pairs.push((kb, vb));
            }
            encoded_pairs.sort_by(|a, b| a.0.cmp(&b.0));
            for w in encoded_pairs.windows(2) {
                if w[0].0 == w[1].0 {
                    return Err(Error::new(ErrorCode::DuplicateKey, "duplicate key"));
                }
            }
            write_head(5, encoded_pairs.len() as u64, out);
            for (kb, vb) in encoded_pairs {
                out.extend_from_slice(&kb);
                out.extend_from_slice(&vb);
            }
            Ok(())
        }
        CborValue::Tag(num, inner) => {
            write_head(6, *num, out);
            encode_into(inner, out)
        }
        CborValue::Bool(b) => {
            out.push(if *b { 0xF5 } else { 0xF4 });
            Ok(())
        }
        CborValue::Null => {
            out.push(0xF6);
            Ok(())
        }
        CborValue::Undefined => {
            out.push(0xF7);
            Ok(())
        }
        CborValue::Simple(v) => {
            if *v < 24 {
                out.push(0xE0 | *v);
            } else if *v >= 32 {
                out.push(0xF8);
                out.push(*v);
            } else {
                return Err(Error::new(ErrorCode::Cbor, "reserved simple value"));
            }
            Ok(())
        }
        CborValue::Float(v) => {
            encode_float_preferred(*v, out);
            Ok(())
        }
    }
}

/// Decode one CBOR data item with default limits and lenient (non-deterministic) mode.
pub fn decode(data: &[u8]) -> Result<CborValue> {
    decode_with_options(data, &DecodeLimits::DEFAULT, false)
}

/// Decode one CBOR data item with explicit limits and deterministic-encoding checking.
pub fn decode_with_options(
    data: &[u8],
    limits: &DecodeLimits,
    deterministic: bool,
) -> Result<CborValue> {
    if let Some(max_in) = limits.max_input_bytes {
        if data.len() > max_in {
            return Err(Error::at(ErrorCode::Input, "input byte limit", 0));
        }
    }
    let mut reader = Reader {
        data,
        pos: 0,
        limits,
        deterministic,
        remaining: limits.max_items,
    };
    let item = reader.read_item(0, false)?;
    if reader.pos != data.len() {
        return Err(Error::at(ErrorCode::Trailing, "trailing bytes", reader.pos));
    }
    Ok(item)
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
    limits: &'a DecodeLimits,
    deterministic: bool,
    remaining: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let end = self
            .pos
            .checked_add(count)
            .ok_or_else(|| Error::at(ErrorCode::Truncated, "truncated CBOR", self.pos))?;
        if end > self.data.len() {
            return Err(Error::at(ErrorCode::Truncated, "truncated CBOR", self.pos));
        }
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn read_item(&mut self, depth: usize, bignum: bool) -> Result<CborValue> {
        let start = self.pos;
        if depth > self.limits.max_depth {
            return Err(Error::at(ErrorCode::Depth, "depth limit", start));
        }
        if self.remaining == 0 {
            return Err(Error::at(ErrorCode::Items, "item limit", start));
        }
        self.remaining -= 1;

        let initial = self.take(1)?[0];
        let major = initial >> 5;
        let ai = initial & 0x1F;

        if bignum && major != 2 {
            return Err(Error::at(ErrorCode::Cbor, "expected bignum byte string", start));
        }

        if major == 7 {
            return match ai {
                0..=19 => Ok(CborValue::Simple(ai)),
                20 => Ok(CborValue::Bool(false)),
                21 => Ok(CborValue::Bool(true)),
                22 => Ok(CborValue::Null),
                23 => Ok(CborValue::Undefined),
                24 => {
                    let v = self.take(1)?[0];
                    if v < 32 {
                        return Err(Error::at(ErrorCode::Cbor, "invalid simple value", start));
                    }
                    Ok(CborValue::Simple(v))
                }
                25 | 26 | 27 => {
                    let val = match ai {
                        25 => {
                            let b = self.take(2)?;
                            decode_f16(u16::from_be_bytes([b[0], b[1]]))
                        }
                        26 => {
                            let b = self.take(4)?;
                            f32::from_be_bytes([b[0], b[1], b[2], b[3]]) as f64
                        }
                        _ => {
                            let b = self.take(8)?;
                            f64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
                        }
                    };
                    if self.deterministic {
                        let mut expected = Vec::with_capacity(9);
                        encode_float_preferred(val, &mut expected);
                        if expected.as_slice() != &self.data[start..self.pos] {
                            return Err(Error::at(
                                ErrorCode::NonDeterministic,
                                "non-preferred float",
                                start,
                            ));
                        }
                    }
                    Ok(CborValue::Float(val))
                }
                _ => Err(Error::at(ErrorCode::Cbor, "unsupported simple value", start)),
            };
        }

        if ai >= 28 {
            return Err(Error::at(ErrorCode::Cbor, "reserved or indefinite head", start));
        }

        let n: u64 = if ai < 24 {
            ai as u64
        } else {
            let (val, min) = match ai {
                24 => (self.take(1)?[0] as u64, 24u64),
                25 => {
                    let b = self.take(2)?;
                    (u16::from_be_bytes([b[0], b[1]]) as u64, 256u64)
                }
                26 => {
                    let b = self.take(4)?;
                    (u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as u64, 65536u64)
                }
                27 => {
                    let b = self.take(8)?;
                    (
                        u64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]),
                        1u64 << 32,
                    )
                }
                _ => unreachable!(),
            };
            if val < min {
                return Err(Error::at(
                    ErrorCode::NonDeterministic,
                    "non-preferred head",
                    start,
                ));
            }
            val
        };

        match major {
            0 => Ok(CborValue::Int(BigInt::from_u64(n))),
            1 => Ok(CborValue::Int(BigInt::from_cbor_neg_u64(n))),
            2 | 3 => {
                if bignum {
                    if n > self.limits.max_bignum_bytes as u64 {
                        return Err(Error::at(ErrorCode::Bignum, "bignum limit", start));
                    }
                    if n <= 8 {
                        return Err(Error::at(
                            ErrorCode::NonDeterministic,
                            "non-preferred bignum",
                            start,
                        ));
                    }
                }
                if n > self.limits.max_string_bytes as u64 {
                    return Err(Error::at(ErrorCode::String, "string limit", start));
                }
                let len = usize::try_from(n)
                    .map_err(|_| Error::at(ErrorCode::String, "string limit", start))?;
                let payload_start = self.pos;
                let raw = self.take(len)?;
                if major == 2 {
                    Ok(CborValue::Bytes(raw.to_vec()))
                } else {
                    match core::str::from_utf8(raw) {
                        Ok(s) => Ok(CborValue::Text(s.to_string())),
                        Err(e) => Err(Error::at(
                            ErrorCode::Utf8,
                            "invalid UTF-8",
                            payload_start + e.valid_up_to(),
                        )),
                    }
                }
            }
            4 => {
                if n > self.limits.max_array_items as u64 {
                    return Err(Error::at(ErrorCode::Array, "array limit", start));
                }
                if n > self.remaining as u64 {
                    return Err(Error::at(ErrorCode::Items, "item limit", start));
                }
                let len = n as usize;
                let mut items = Vec::with_capacity(len.min(1024));
                for _ in 0..len {
                    items.push(self.read_item(depth + 1, false)?);
                }
                Ok(CborValue::Array(items))
            }
            5 => {
                if n > self.limits.max_map_pairs as u64 {
                    return Err(Error::at(ErrorCode::Map, "map limit", start));
                }
                if n > (self.remaining / 2) as u64 {
                    return Err(Error::at(ErrorCode::Items, "item limit", start));
                }
                let len = n as usize;
                let mut entries = Vec::with_capacity(len.min(1024));
                let mut seen: BTreeSet<&'a [u8]> = BTreeSet::new();
                let mut prev: Option<&'a [u8]> = None;
                for _ in 0..len {
                    let key_start = self.pos;
                    let key = self.read_item(depth + 1, false)?;
                    if !matches!(key, CborValue::Int(_) | CborValue::Text(_)) {
                        return Err(Error::at(ErrorCode::Cbor, "unsupported key", key_start));
                    }
                    let key_bytes = &self.data[key_start..self.pos];
                    if !seen.insert(key_bytes) {
                        return Err(Error::at(
                            ErrorCode::DuplicateKey,
                            "duplicate key",
                            key_start,
                        ));
                    }
                    if self.deterministic {
                        if let Some(p) = prev {
                            if key_bytes <= p {
                                return Err(Error::at(
                                    ErrorCode::NonDeterministic,
                                    "map key order",
                                    key_start,
                                ));
                            }
                        }
                        prev = Some(key_bytes);
                    }
                    let val = self.read_item(depth + 1, false)?;
                    entries.push((key, val));
                }
                Ok(CborValue::Map(entries))
            }
            6 => {
                let is_bignum = n == 2 || n == 3;
                let inner = self.read_item(depth + 1, is_bignum)?;
                if is_bignum {
                    let CborValue::Bytes(raw) = inner else {
                        return Err(Error::at(
                            ErrorCode::Cbor,
                            "expected bignum byte string",
                            start,
                        ));
                    };
                    if raw.first() == Some(&0) {
                        return Err(Error::at(
                            ErrorCode::NonDeterministic,
                            "non-preferred bignum",
                            start,
                        ));
                    }
                    let int_val = if n == 2 {
                        BigInt::from_be_bytes_unsigned(&raw)
                    } else {
                        BigInt::from_cbor_neg_be_bytes(&raw)
                    };
                    Ok(CborValue::Int(int_val))
                } else {
                    Ok(CborValue::Tag(n, Box::new(inner)))
                }
            }
            _ => unreachable!(),
        }
    }
}

/// Decode an IEEE 754 binary16 bit pattern to `f64`.
pub fn decode_f16(bits: u16) -> f64 {
    let sign = ((bits >> 15) & 1) as u64;
    let exp = ((bits >> 10) & 0x1F) as i32;
    let frac = (bits & 0x03FF) as u64;

    if exp == 0 {
        if frac == 0 {
            f64::from_bits(sign << 63)
        } else {
            let val = (frac as f64) * (1.0 / 16_777_216.0);
            if sign == 1 { -val } else { val }
        }
    } else if exp == 31 {
        if frac == 0 {
            if sign == 1 {
                f64::NEG_INFINITY
            } else {
                f64::INFINITY
            }
        } else {
            f64::NAN
        }
    } else {
        let f64_exp = (exp - 15 + 1023) as u64;
        let f64_frac = frac << 42;
        f64::from_bits((sign << 63) | (f64_exp << 52) | f64_frac)
    }
}

/// Try to represent `val` losslessly as an IEEE 754 binary16 bit pattern.
pub fn try_encode_f16(val: f64) -> Option<u16> {
    if val.is_nan() {
        return Some(0x7E00);
    }
    let bits = val.to_bits();
    let sign = ((bits >> 63) & 1) as u16;
    let exp64 = ((bits >> 52) & 0x7FF) as i32;
    let frac64 = bits & 0x000F_FFFF_FFFF_FFFF;

    if exp64 == 0x7FF {
        // Infinity
        return Some((sign << 15) | 0x7C00);
    }
    if exp64 == 0 && frac64 == 0 {
        return Some(sign << 15);
    }

    let e = exp64 - 1023;
    if (-14..=15).contains(&e) {
        if (frac64 & ((1u64 << 42) - 1)) != 0 {
            return None;
        }
        Some((sign << 15) | (((e + 15) as u16) << 10) | ((frac64 >> 42) as u16))
    } else if (-24..=-15).contains(&e) {
        let sig = (1u64 << 52) | frac64;
        let shift = ((-14 - e) + 42) as u32;
        if (sig & ((1u64 << shift) - 1)) != 0 {
            return None;
        }
        Some((sign << 15) | ((sig >> shift) as u16))
    } else {
        None
    }
}

/// Encode bytes as uppercase hexadecimal.
pub fn to_hex_upper(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

/// Encode bytes as lowercase hexadecimal.
pub fn to_hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

/// Decode a hexadecimal string (even length, ASCII hex digits).
pub fn from_hex(s: &str) -> core::result::Result<Vec<u8>, String> {
    let bytes = s.as_bytes();
    if bytes.len() % 2 != 0 {
        return Err("odd hex length".to_string());
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let hi = hex_nibble(pair[0]).ok_or_else(|| format!("invalid hex byte: {}", pair[0]))?;
        let lo = hex_nibble(pair[1]).ok_or_else(|| format!("invalid hex byte: {}", pair[1]))?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

/// Render a CBOR data item in RFC 8949 Section 8 diagnostic notation.
///
/// Useful for debugging, logging, and optional stringification of non-text map
/// keys or unknown tags during JSON conversion.
pub fn diagnostic(value: &CborValue) -> String {
    let mut out = String::new();
    write_diagnostic(value, &mut out);
    out
}

fn write_diagnostic(value: &CborValue, out: &mut String) {
    match value {
        CborValue::Int(n) => out.push_str(&n.to_string()),
        CborValue::Bytes(b) => {
            out.push_str("h'");
            out.push_str(&to_hex_lower(b));
            out.push('\'');
        }
        CborValue::Text(s) => write_json_string(s, out),
        CborValue::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                write_diagnostic(item, out);
            }
            out.push(']');
        }
        CborValue::Map(entries) => {
            out.push('{');
            for (i, (k, v)) in entries.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                write_diagnostic(k, out);
                out.push_str(": ");
                write_diagnostic(v, out);
            }
            out.push('}');
        }
        CborValue::Tag(num, inner) => {
            use core::fmt::Write;
            let _ = write!(out, "{num}(");
            write_diagnostic(inner, out);
            out.push(')');
        }
        CborValue::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        CborValue::Null => out.push_str("null"),
        CborValue::Undefined => out.push_str("undefined"),
        CborValue::Simple(v) => {
            use core::fmt::Write;
            let _ = write!(out, "simple({v})");
        }
        CborValue::Float(v) => {
            if v.is_nan() {
                out.push_str("NaN");
            } else if *v == f64::INFINITY {
                out.push_str("Infinity");
            } else if *v == f64::NEG_INFINITY {
                out.push_str("-Infinity");
            } else if v.to_bits() == (-0.0f64).to_bits() {
                out.push_str("-0.0");
            } else {
                let s = v.to_string();
                out.push_str(&s);
                if !s.contains('.') && !s.contains('e') && !s.contains('E') {
                    out.push_str(".0");
                }
            }
        }
    }
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}
