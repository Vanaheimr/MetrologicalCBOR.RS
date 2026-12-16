//! Metrological text format parser and canonical/ASCII renderer (metrological-text.md §2).

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::cbor::CborValue;
use crate::decimal::{parse_small_i32, Decimal};
use crate::errors::{Error, ErrorCode, Result};
use crate::model::{Measurement, Uncertainty, UnitExponent, UnitExpr, UnitFactor};
use crate::registry::UnitRegistry;
use crate::units::{Distribution, Prefix, Unit};

/// Options controlling metrological text rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FormatOptions {
    /// Emit ASCII operators (`+/-`, `*`, `x10^`, `nu=`) instead of Unicode (`±`, `·`, `×10^`, `ν=`).
    ///
    /// Matches `MetrologicalCBOR.TS`'s `formatAscii` capability. Unit symbols themselves
    /// remain the registered symbols (the output parses back to identical canonical CBOR).
    pub ascii: bool,
}

/// Parse metrological text into a canonical tag 44252 `CborValue`.
pub fn parse_tag(text: &str, registry: &UnitRegistry) -> Result<CborValue> {
    let m = parse_measurement(text, registry)?;
    Ok(m.to_tag())
}

/// Render a tag 44252 `CborValue` into its canonical metrological text form.
pub fn render_tag(item: &CborValue, registry: &UnitRegistry) -> Result<String> {
    render_tag_with_options(item, registry, FormatOptions::default())
}

/// Render a tag 44252 `CborValue` with explicit formatting options (canonical or ASCII).
pub fn render_tag_with_options(
    item: &CborValue,
    registry: &UnitRegistry,
    options: FormatOptions,
) -> Result<String> {
    let m = Measurement::from_tag_with_registry(item, registry)?;
    Ok(render_measurement_with_options(&m, options))
}

/// Render a validated `Measurement` into canonical metrological text.
pub fn render_measurement(m: &Measurement) -> String {
    render_measurement_with_options(m, FormatOptions::default())
}

/// Render a validated `Measurement` with explicit formatting options (canonical or ASCII).
pub fn render_measurement_with_options(m: &Measurement, options: FormatOptions) -> String {
    let value_text = m.value().to_string();
    let mut head = String::new();
    let mut tail = String::new();

    let pm = if options.ascii { "+/-" } else { "±" };
    let nu = if options.ascii { "nu" } else { "ν" };

    if let Some(unc) = m.uncertainty() {
        head.push('(');
        head.push_str(&value_text);
        head.push(' ');
        head.push_str(pm);
        head.push_str(&unc.magnitude().to_string());
        head.push(')');

        if let Some(k) = unc.coverage_factor() {
            if !k.is_one() {
                tail.push_str(", k=");
                tail.push_str(&k.to_string());
            }
        }
        if let Some(p) = unc.coverage_probability() {
            tail.push_str(", p=");
            tail.push_str(&p.to_string());
        }
        if let Some(dist) = unc.distribution() {
            tail.push_str(", dist=");
            tail.push_str(dist.name());
        }
        if let Some(dof) = unc.degrees_of_freedom() {
            tail.push_str(", ");
            tail.push_str(nu);
            tail.push('=');
            tail.push_str(&dof.to_string());
        }
    } else {
        head.push_str(&value_text);
    }

    let unit_str = format_unit_part(m.unit(), m.prefix(), m.registry(), options.ascii);
    let mut out = String::with_capacity(head.len() + unit_str.len() + tail.len());
    out.push_str(&head);
    out.push_str(&unit_str);
    out.push_str(&tail);
    out
}

fn format_unit_part(
    unit: &UnitExpr,
    prefix: Prefix,
    registry: &UnitRegistry,
    ascii: bool,
) -> String {
    let mut tokens: Vec<String> = Vec::new();
    let (first_id, first_is_power_one) = match unit {
        UnitExpr::Named(u) => {
            tokens.push(u.symbol().to_string());
            (u.id(), true)
        }
        UnitExpr::Product(factors) => {
            for f in factors {
                let mut tok = f.unit.symbol().to_string();
                match f.exponent {
                    UnitExponent::Int(1) => {}
                    UnitExponent::Int(n) => {
                        tok.push('^');
                        tok.push_str(&n.to_string());
                    }
                    UnitExponent::Rational(n, d) => {
                        tok.push('^');
                        tok.push_str(&n.to_string());
                        tok.push('/');
                        tok.push_str(&d.to_string());
                    }
                }
                tokens.push(tok);
            }
            (factors[0].unit.id(), factors[0].exponent.is_one())
        }
    };

    let mut scale = String::new();
    if prefix != Prefix::None {
        let first_sym = registry
            .by_id(first_id as u64)
            .expect("validated unit")
            .symbol();
        let candidate = format!("{}{}", prefix.symbol(), first_sym);
        let foldable = first_id != Unit::One.id()
            && first_is_power_one
            && !Unit::is_powered_symbol(first_id)
            && split_symbol(&candidate, registry).ok() == Some((first_id, prefix));
        if foldable {
            tokens[0] = candidate;
        } else {
            let mul = if ascii { "x" } else { "×" };
            scale = format!("{mul}10^{}", prefix.exponent());
        }
    }

    let sep = if ascii { "*" } else { "·" };
    format!("{} {}", scale, tokens.join(sep))
}

/// Split a unit token (without `^exponent`) into `(unit_id, prefix)`.
///
/// Exact symbol lookup always takes precedence over prefix splitting.
pub(crate) fn split_symbol(symbol: &str, registry: &UnitRegistry) -> Result<(u16, Prefix)> {
    if let Some(id) = registry.find_id(symbol) {
        return Ok((id, Prefix::None));
    }
    for &prefix in Prefix::NON_EMPTY_LONGEST_FIRST {
        let p_sym = prefix.symbol();
        if let Some(rest) = symbol.strip_prefix(p_sym) {
            if let Some(id) = registry.find_id(rest) {
                if !Unit::is_powered_symbol(id) {
                    return Ok((id, prefix));
                }
            }
        }
    }
    Err(Error::new(ErrorCode::Unit, "unknown symbol"))
}

fn translate_superscript_char(ch: char) -> Option<char> {
    match ch {
        '⁻' => Some('-'),
        '⁰' => Some('0'),
        '¹' => Some('1'),
        '²' => Some('2'),
        '³' => Some('3'),
        '⁴' => Some('4'),
        '⁵' => Some('5'),
        '⁶' => Some('6'),
        '⁷' => Some('7'),
        '⁸' => Some('8'),
        '⁹' => Some('9'),
        _ => None,
    }
}

fn normalize_input(text: &str) -> String {
    let trimmed = text.trim();
    let replaced = trimmed.replace('μ', "µ").replace('Ω', "Ω");
    let mut out = String::with_capacity(replaced.len() + 4);
    let chars: Vec<char> = replaced.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        out.push(chars[i]);
        if i >= 1 && chars[i - 1] == '1' && chars[i] == '0' {
            let mut j = i + 1;
            if j < chars.len() && translate_superscript_char(chars[j]).is_some() {
                out.push('^');
                while j < chars.len() {
                    if let Some(ascii) = translate_superscript_char(chars[j]) {
                        out.push(ascii);
                        j += 1;
                    } else {
                        break;
                    }
                }
                i = j;
                continue;
            }
        }
        i += 1;
    }
    out
}

fn parse_measurement(text: &str, registry: &UnitRegistry) -> Result<Measurement> {
    let normalized = normalize_input(text);
    if normalized.is_empty() {
        return Err(Error::new(ErrorCode::Text, "empty reading text"));
    }

    let mut parts = normalized.split(',');
    let main = parts.next().unwrap().trim();
    let statements: Vec<&str> = parts.map(|s| s.trim()).collect();

    let (value_str, unc_str, explicit_scale, unit_expr_str) = parse_main(main)?;
    let value = Decimal::parse(value_str)?;

    let mut prefix = match explicit_scale {
        Some(scale_str) => {
            let exp = parse_small_i32(scale_str)?;
            Prefix::from_exponent(exp as i64)
                .ok_or_else(|| Error::new(ErrorCode::Prefix, "invalid prefix"))?
        }
        None => Prefix::None,
    };

    let mut factors: Vec<UnitFactor> = Vec::new();
    for raw_token in split_unit_factors(unit_expr_str)? {
        let owned_token: String;
        let token = if registry.find_id(raw_token).is_some() {
            raw_token
        } else if let Some(converted) = convert_trailing_superscripts(raw_token) {
            owned_token = converted;
            &owned_token
        } else {
            raw_token
        };

        let (sym, exp_opt) = match token.split_once('^') {
            Some((s, p)) => (s, Some(p)),
            None => (token, None),
        };

        let (unit_id, folded) = split_symbol(sym, registry)?;
        let unit = registry.by_id(unit_id as u64)?.clone();
        let exponent = match exp_opt {
            None => UnitExponent::Int(1),
            Some(power_str) => parse_unit_power(power_str)?,
        };

        if folded != Prefix::None {
            if !factors.is_empty() || explicit_scale.is_some() || !exponent.is_one() {
                return Err(Error::new(ErrorCode::Prefix, "misplaced prefix"));
            }
            prefix = folded;
        }
        factors.push(UnitFactor { unit, exponent });
    }

    let unit_expr = if factors.len() == 1 && factors[0].exponent.is_one() {
        UnitExpr::Named(factors.pop().unwrap().unit)
    } else {
        UnitExpr::product(factors)?
    };

    if !statements.is_empty() && unc_str.is_none() {
        return Err(Error::new(ErrorCode::Uncertainty, "missing uncertainty"));
    }

    let uncertainty = if let Some(mag_str) = unc_str {
        let magnitude = Decimal::parse(mag_str)?;
        let mut k: Option<Decimal> = None;
        let mut p: Option<Decimal> = None;
        let mut dist: Option<Distribution> = None;
        let mut dof: Option<Decimal> = None;
        let mut seen: BTreeSet<&str> = BTreeSet::new();

        for entry in statements {
            let (raw_key, arg) = entry
                .split_once('=')
                .ok_or_else(|| Error::new(ErrorCode::Uncertainty, "invalid statement"))?;
            let key = if raw_key == "nu" { "ν" } else { raw_key };
            if !matches!(key, "k" | "p" | "dist" | "ν") {
                return Err(Error::new(ErrorCode::Uncertainty, "invalid statement"));
            }
            if !seen.insert(key) {
                return Err(Error::new(ErrorCode::Uncertainty, "duplicate statement"));
            }
            match key {
                "k" => {
                    let parsed = Decimal::parse(arg)?;
                    if !parsed.is_positive() {
                        return Err(Error::new(
                            ErrorCode::Uncertainty,
                            "coverage factor must be positive",
                        ));
                    }
                    if !parsed.is_one() {
                        k = Some(parsed);
                    }
                }
                "p" => {
                    p = Some(Decimal::parse(arg)?);
                }
                "dist" => {
                    dist = Some(Distribution::from_name(arg).ok_or_else(|| {
                        Error::new(ErrorCode::Uncertainty, "unknown distribution")
                    })?);
                }
                "ν" => {
                    dof = Some(Decimal::parse(arg)?);
                }
                _ => unreachable!(),
            }
        }
        Some(Uncertainty::new(magnitude, k, p, dist, dof)?)
    } else {
        None
    };

    Measurement::with_registry(value, unit_expr, prefix, uncertainty, registry.clone())
}

fn parse_main(main: &str) -> Result<(&str, Option<&str>, Option<&str>, &str)> {
    let mut rest = main;
    let (value_str, unc_str);

    if let Some(after_open) = rest.strip_prefix('(') {
        let s = after_open.trim_start();
        let (v, after_v) = take_number_prefix(s)?;
        let s = after_v.trim_start();
        let after_pm = if let Some(r) = s.strip_prefix('±') {
            r
        } else if let Some(r) = s.strip_prefix("+/-") {
            r
        } else if let Some(r) = s.strip_prefix("+-") {
            r
        } else {
            return Err(Error::new(ErrorCode::Text, "invalid reading syntax"));
        };
        let s = after_pm.trim_start();
        let (u, after_u) = take_number_prefix(s)?;
        let s = after_u.trim_start();
        let after_close = s
            .strip_prefix(')')
            .ok_or_else(|| Error::new(ErrorCode::Text, "invalid reading syntax"))?;
        value_str = v;
        unc_str = Some(u);
        rest = after_close;
    } else {
        let (v, after_v) = take_number_prefix(rest)?;
        value_str = v;
        unc_str = None;
        rest = after_v;
    }

    let explicit_scale = if let Some(after_mul) = rest
        .strip_prefix('×')
        .or_else(|| rest.strip_prefix('*'))
        .or_else(|| rest.strip_prefix('x'))
    {
        let after_10 = after_mul
            .strip_prefix("10^")
            .ok_or_else(|| Error::new(ErrorCode::Text, "invalid reading syntax"))?;
        let bytes = after_10.as_bytes();
        let mut idx = 0;
        if idx < bytes.len() && bytes[idx] == b'-' {
            idx += 1;
        }
        let digit_start = idx;
        while idx < bytes.len() && bytes[idx].is_ascii_digit() {
            idx += 1;
        }
        if idx == digit_start {
            return Err(Error::new(ErrorCode::Text, "invalid reading syntax"));
        }
        let scale_str = &after_10[..idx];
        rest = &after_10[idx..];
        Some(scale_str)
    } else {
        None
    };

    let trimmed = rest.trim_start();
    if trimmed.len() == rest.len() || trimmed.is_empty() {
        return Err(Error::new(ErrorCode::Text, "invalid reading syntax"));
    }

    Ok((value_str, unc_str, explicit_scale, trimmed))
}

fn take_number_prefix(s: &str) -> Result<(&str, &str)> {
    let bytes = s.as_bytes();
    let mut pos = 0;
    if pos < bytes.len() && (bytes[pos] == b'+' || bytes[pos] == b'-') {
        pos += 1;
    }
    let whole_start = pos;
    while pos < bytes.len() && bytes[pos].is_ascii_digit() {
        pos += 1;
    }
    if pos == whole_start {
        return Err(Error::new(ErrorCode::Text, "invalid reading syntax"));
    }
    if pos < bytes.len() && bytes[pos] == b'.' {
        pos += 1;
        let frac_start = pos;
        while pos < bytes.len() && bytes[pos].is_ascii_digit() {
            pos += 1;
        }
        if pos == frac_start {
            return Err(Error::new(ErrorCode::Text, "invalid reading syntax"));
        }
    }
    if pos < bytes.len() && (bytes[pos] == b'e' || bytes[pos] == b'E') {
        let save = pos;
        pos += 1;
        if pos < bytes.len() && (bytes[pos] == b'+' || bytes[pos] == b'-') {
            pos += 1;
        }
        let exp_start = pos;
        while pos < bytes.len() && bytes[pos].is_ascii_digit() {
            pos += 1;
        }
        if pos == exp_start {
            pos = save;
        }
    }
    Ok((&s[..pos], &s[pos..]))
}

fn split_unit_factors(expr: &str) -> Result<Vec<&str>> {
    let mut out = Vec::new();
    for raw in expr.split(|c| c == '·' || c == '*') {
        let tok = raw.trim();
        if tok.is_empty() {
            return Err(Error::new(ErrorCode::Unit, "empty unit factor"));
        }
        out.push(tok);
    }
    if out.is_empty() {
        return Err(Error::new(ErrorCode::Unit, "empty unit expression"));
    }
    Ok(out)
}

fn convert_trailing_superscripts(token: &str) -> Option<String> {
    let mut split_byte = token.len();
    for (idx, ch) in token.char_indices().rev() {
        if translate_superscript_char(ch).is_some() {
            split_byte = idx;
        } else {
            break;
        }
    }
    if split_byte == token.len() {
        return None;
    }
    let mut out = String::with_capacity(token.len() + 1);
    out.push_str(&token[..split_byte]);
    out.push('^');
    for ch in token[split_byte..].chars() {
        out.push(translate_superscript_char(ch).unwrap());
    }
    Some(out)
}

fn parse_unit_power(power: &str) -> Result<UnitExponent> {
    if let Some((num_s, den_s)) = power.split_once('/') {
        if !is_signed_digits(num_s) || !is_unsigned_digits(den_s) {
            return Err(Error::new(ErrorCode::Unit, "invalid unit power"));
        }
        let n = parse_small_i32(num_s)? as i64;
        let d = parse_small_i32(den_s)?;
        if d <= 0 {
            return Err(Error::new(ErrorCode::Unit, "noncanonical rational"));
        }
        UnitExponent::rational(n, d as u64)
    } else {
        if !is_signed_digits(power) {
            return Err(Error::new(ErrorCode::Unit, "invalid unit power"));
        }
        let n = parse_small_i32(power)? as i64;
        UnitExponent::int(n)
    }
}

fn is_unsigned_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn is_signed_digits(s: &str) -> bool {
    let rest = s.strip_prefix('-').unwrap_or(s);
    is_unsigned_digits(rest)
}
