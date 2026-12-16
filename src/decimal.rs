//! Exact scale-preserving decimal numbers for Metrological CBOR.

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;
use core::str::FromStr;

use crate::bigint::BigInt;
use crate::errors::{Error, ErrorCode, Result};

/// Maximum number of significant mantissa digits accepted by the model.
pub const MAX_DIGITS: usize = 1000;

/// Maximum magnitude of the decimal exponent in metrological values.
pub const MAX_EXPONENT: i32 = 10_000;

/// Maximum magnitude of the decimal exponent in document-level tag 4 values.
pub const MAX_DOCUMENT_EXPONENT: i32 = 65_536;

/// Rounding mode for explicit decimal division (e.g. computing standard uncertainty `u = U / k`).
///
/// There is intentionally no default: rounding a metrological quotient is a
/// conscious caller decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RoundingMode {
    /// Round to nearest, ties to even (the GUM's usual choice).
    HalfEven,
    /// Round to nearest, ties away from zero.
    HalfUp,
    /// Truncate toward zero.
    Truncate,
}

/// An exact decimal number preserving fractional scale (`coefficient * 10^exponent`).
///
/// Representation invariants (per tag 44252 §3.1):
/// - `exponent <= 0` (integral values always have `exponent == 0`).
/// - `|coefficient| < 10^MAX_DIGITS` and `-MAX_EXPONENT <= exponent <= 0`.
/// - Equality (`PartialEq`) compares both `coefficient` and `exponent`: `1.10 != 1.1`.
/// - Use [`compare_quantity`](Self::compare_quantity) to compare numerical values
///   independently of resolution (`1.10` equals `1.1`).
/// - Zero does not retain sign: `-0.0` equals `0.0`.
#[derive(Debug, Clone, Eq, PartialEq, Hash)]
pub struct Decimal {
    coefficient: BigInt,
    exponent: i32,
}

impl Decimal {
    /// Construct a `Decimal` from an exact integer (exponent `0`).
    pub fn from_int(value: impl Into<BigInt>) -> Result<Self> {
        let coefficient = value.into();
        if coefficient.cmp_abs_pow10(MAX_DIGITS as u32) != Ordering::Less {
            return Err(Error::new(ErrorCode::Mantissa, "mantissa limit"));
        }
        Ok(Self {
            coefficient,
            exponent: 0,
        })
    }

    /// Construct a `Decimal` from `(coefficient, exponent)`.
    ///
    /// Non-negative exponents expand into integers within the mantissa limit.
    pub fn from_parts(coefficient: BigInt, exponent: i32) -> Result<Self> {
        if exponent.abs() > MAX_EXPONENT {
            return Err(Error::new(ErrorCode::Exponent, "decimal exponent limit"));
        }
        if coefficient.is_zero() {
            return Ok(Self {
                coefficient: BigInt::zero(),
                exponent: if exponent < 0 { exponent } else { 0 },
            });
        }
        if exponent < 0 {
            if coefficient.cmp_abs_pow10(MAX_DIGITS as u32) != Ordering::Less {
                return Err(Error::new(ErrorCode::Mantissa, "mantissa limit"));
            }
            Ok(Self {
                coefficient,
                exponent,
            })
        } else {
            let digits = coefficient.to_abs_decimal_string().len();
            if digits + (exponent as usize) > MAX_DIGITS {
                return Err(Error::new(ErrorCode::Mantissa, "mantissa limit"));
            }
            Ok(Self {
                coefficient: coefficient.mul_pow10(exponent as u32),
                exponent: 0,
            })
        }
    }

    /// Construct a `Decimal` directly from a wire tag-4 decimal fraction, where
    /// the exponent MUST be strictly negative.
    pub fn from_wire_fraction(coefficient: BigInt, exponent: i32) -> Result<Self> {
        if !(-MAX_EXPONENT..0).contains(&exponent) {
            return Err(Error::new(ErrorCode::Exponent, "invalid exponent"));
        }
        if coefficient.cmp_abs_pow10(MAX_DIGITS as u32) != Ordering::Less {
            return Err(Error::new(ErrorCode::Mantissa, "mantissa limit"));
        }
        Ok(Self {
            coefficient,
            exponent,
        })
    }

    /// Parse a decimal number in metrological text syntax (`[+-]?[0-9]+(\.[0-9]+)?([eE][+-]?[0-9]+)?`).
    pub fn parse(text: &str) -> Result<Self> {
        let (coeff, exp) = parse_decimal_parts(text, MAX_EXPONENT, true)?;
        if exp < 0 {
            Ok(Self {
                coefficient: coeff,
                exponent: exp,
            })
        } else {
            Ok(Self {
                coefficient: coeff,
                exponent: 0,
            })
        }
    }

    pub fn coefficient(&self) -> &BigInt {
        &self.coefficient
    }

    pub fn exponent(&self) -> i32 {
        self.exponent
    }

    pub fn is_zero(&self) -> bool {
        self.coefficient.is_zero()
    }

    pub fn is_negative(&self) -> bool {
        self.coefficient.is_negative()
    }

    pub fn is_positive(&self) -> bool {
        self.coefficient.is_positive()
    }

    /// True when the numerical value equals 1 (e.g. `1`, `1.0`, `1.00`).
    pub fn is_one(&self) -> bool {
        self.coefficient.is_positive()
            && self.coefficient.cmp_abs_pow10((-self.exponent) as u32) == Ordering::Equal
    }

    /// True when the numerical value is in the half-open interval `]0, 1]`.
    pub fn is_valid_probability(&self) -> bool {
        self.coefficient.is_positive()
            && self.coefficient.cmp_abs_pow10((-self.exponent) as u32) != Ordering::Greater
    }

    /// Shift the decimal exponent by `shift` without rounding (used by `to_prefix`).
    pub fn rescale(&self, shift: i32) -> Result<Self> {
        let new_exp = self
            .exponent
            .checked_add(shift)
            .ok_or_else(|| Error::new(ErrorCode::Exponent, "decimal exponent limit"))?;
        Self::from_parts(self.coefficient.clone(), new_exp)
    }

    /// Compare two decimals by numerical quantity (ignoring resolution).
    ///
    /// For example, `5.0` and `5` compare `Ordering::Equal`.
    pub fn compare_quantity(&self, other: &Self) -> Ordering {
        compare_scaled_parts(
            &self.coefficient,
            self.exponent,
            &other.coefficient,
            other.exponent,
        )
    }

    /// Exact addition preserving the finer decimal scale without rounding.
    pub fn checked_add(&self, other: &Self) -> Result<Self> {
        let target_exp = self.exponent.min(other.exponent);
        let a = self.coefficient.mul_pow10((self.exponent - target_exp) as u32);
        let b = other.coefficient.mul_pow10((other.exponent - target_exp) as u32);
        Self::from_parts(&a + &b, target_exp)
    }

    /// Exact subtraction preserving the finer decimal scale without rounding.
    pub fn checked_sub(&self, other: &Self) -> Result<Self> {
        let target_exp = self.exponent.min(other.exponent);
        let a = self.coefficient.mul_pow10((self.exponent - target_exp) as u32);
        let b = other.coefficient.mul_pow10((other.exponent - target_exp) as u32);
        Self::from_parts(&a - &b, target_exp)
    }

    /// Divide `self` by `divisor`, rounding to `scale` decimal places (`scale >= 0`).
    ///
    /// Used e.g. to compute the GUM standard uncertainty `u = U / k`.
    pub fn divide(&self, divisor: &Self, scale: u32, rounding: RoundingMode) -> Result<Self> {
        if divisor.is_zero() {
            return Err(Error::new(ErrorCode::Number, "division by zero"));
        }
        let scale_i32 = i32::try_from(scale)
            .map_err(|_| Error::new(ErrorCode::Exponent, "decimal exponent limit"))?;
        if scale_i32 > MAX_EXPONENT {
            return Err(Error::new(ErrorCode::Exponent, "decimal exponent limit"));
        }
        let shift = (self.exponent as i64) - (divisor.exponent as i64) + (scale_i32 as i64);
        let (numerator, denominator) = if shift >= 0 {
            (
                self.coefficient.mul_pow10(shift as u32),
                divisor.coefficient.clone(),
            )
        } else {
            (
                self.coefficient.clone(),
                divisor.coefficient.mul_pow10((-shift) as u32),
            )
        };
        let quotient = divide_rounded(&numerator, &denominator, rounding)?;
        Self::from_parts(quotient, -scale_i32)
    }
}

/// Exact quantity comparison of `(a_coeff * 10^a_exp)` vs `(b_coeff * 10^b_exp)`.
pub(crate) fn compare_scaled_parts(
    a_coeff: &BigInt,
    a_exp: i32,
    b_coeff: &BigInt,
    b_exp: i32,
) -> Ordering {
    let a_sign = if a_coeff.is_zero() {
        0i8
    } else if a_coeff.is_negative() {
        -1
    } else {
        1
    };
    let b_sign = if b_coeff.is_zero() {
        0i8
    } else if b_coeff.is_negative() {
        -1
    } else {
        1
    };
    if a_sign != b_sign {
        return a_sign.cmp(&b_sign);
    }
    if a_sign == 0 {
        return Ordering::Equal;
    }
    if a_exp == b_exp {
        return a_coeff.cmp(b_coeff);
    }
    if a_exp > b_exp {
        let diff = (a_exp as i64 - b_exp as i64) as u32;
        a_coeff.mul_pow10(diff).cmp(b_coeff)
    } else {
        let diff = (b_exp as i64 - a_exp as i64) as u32;
        a_coeff.cmp(&b_coeff.mul_pow10(diff))
    }
}

fn divide_rounded(numerator: &BigInt, denominator: &BigInt, mode: RoundingMode) -> Result<BigInt> {
    let (mut q, r) = numerator
        .div_rem(denominator)
        .ok_or_else(|| Error::new(ErrorCode::Number, "division by zero"))?;
    if r.is_zero() || mode == RoundingMode::Truncate {
        return Ok(q);
    }
    let twice_r = &r.abs() + &r.abs();
    let abs_d = denominator.abs();
    let round_up = match twice_r.cmp(&abs_d) {
        Ordering::Less => false,
        Ordering::Greater => true,
        Ordering::Equal => match mode {
            RoundingMode::HalfUp => true,
            RoundingMode::HalfEven => !q.is_even(),
            RoundingMode::Truncate => false,
        },
    };
    if round_up {
        let neg = numerator.is_negative() != denominator.is_negative();
        let step = BigInt::from_i64(if neg { -1 } else { 1 });
        q = &q + &step;
    }
    Ok(q)
}

impl FromStr for Decimal {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        Self::parse(s)
    }
}

impl fmt::Display for Decimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&format_decimal_parts(&self.coefficient, self.exponent))
    }
}

/// Format `(coefficient, exponent)` without scientific notation.
///
/// Works for both measurement decimals (`exponent <= 0`) and document-level
/// tag 4 decimal fractions (`-65536 <= exponent <= 65536`).
pub fn format_decimal_parts(coefficient: &BigInt, exponent: i32) -> String {
    if exponent >= 0 {
        let mut s = coefficient.to_string();
        if !coefficient.is_zero() && exponent > 0 {
            s.reserve(exponent as usize);
            for _ in 0..exponent {
                s.push('0');
            }
        }
        return s;
    }
    let scale = (-exponent) as usize;
    let abs = coefficient.to_abs_decimal_string();
    let sign = if coefficient.is_negative() { "-" } else { "" };
    if abs.len() <= scale {
        let mut out = String::with_capacity(sign.len() + 2 + scale);
        out.push_str(sign);
        out.push_str("0.");
        for _ in 0..(scale - abs.len()) {
            out.push('0');
        }
        out.push_str(&abs);
        out
    } else {
        let split = abs.len() - scale;
        let mut out = String::with_capacity(sign.len() + abs.len() + 1);
        out.push_str(sign);
        out.push_str(&abs[..split]);
        out.push('.');
        out.push_str(&abs[split..]);
        out
    }
}

/// Parse a small signed integer up to 9 significant digits (used for exponents and powers).
pub fn parse_small_i32(text: &str) -> Result<i32> {
    if text.is_empty() {
        return Err(Error::new(ErrorCode::Number, "invalid integer"));
    }
    let bytes = text.as_bytes();
    let (neg, rest) = match bytes[0] {
        b'-' => (true, &bytes[1..]),
        b'+' => (false, &bytes[1..]),
        _ => (false, bytes),
    };
    if rest.is_empty() || !rest.iter().all(|b| b.is_ascii_digit()) {
        return Err(Error::new(ErrorCode::Number, "invalid integer"));
    }
    let trimmed = match rest.iter().position(|&b| b != b'0') {
        Some(idx) => &rest[idx..],
        None => return Ok(0),
    };
    if trimmed.len() > 9 {
        return Err(Error::new(ErrorCode::Exponent, "exponent limit"));
    }
    let mut val: i32 = 0;
    for &b in trimmed {
        val = val * 10 + (b - b'0') as i32;
    }
    Ok(if neg { -val } else { val })
}

/// Parse a decimal number string into `(coefficient, exponent)` where `exponent <= 0`.
///
/// If `allow_leading_plus` is true, `+` is permitted (metrological text grammar).
/// If false, follows strict RFC 8259 JSON number syntax (no `+`, no leading zeros like `01`).
pub fn parse_decimal_parts(
    text: &str,
    exp_limit: i32,
    allow_leading_plus: bool,
) -> Result<(BigInt, i32)> {
    let bytes = text.as_bytes();
    if bytes.is_empty() {
        return Err(Error::new(ErrorCode::Number, "invalid number"));
    }
    let mut pos = 0;
    let negative = match bytes[pos] {
        b'-' => {
            pos += 1;
            true
        }
        b'+' if allow_leading_plus => {
            pos += 1;
            false
        }
        _ => false,
    };

    let whole_start = pos;
    while pos < bytes.len() && bytes[pos].is_ascii_digit() {
        pos += 1;
    }
    let whole = &bytes[whole_start..pos];
    if whole.is_empty() {
        return Err(Error::new(ErrorCode::Number, "invalid number"));
    }
    if !allow_leading_plus && whole.len() > 1 && whole[0] == b'0' {
        return Err(Error::new(ErrorCode::Number, "leading zero in JSON number"));
    }

    let frac: &[u8] = if pos < bytes.len() && bytes[pos] == b'.' {
        pos += 1;
        let frac_start = pos;
        while pos < bytes.len() && bytes[pos].is_ascii_digit() {
            pos += 1;
        }
        let f = &bytes[frac_start..pos];
        if f.is_empty() {
            return Err(Error::new(ErrorCode::Number, "invalid number"));
        }
        f
    } else {
        &[]
    };

    let power: i32 = if pos < bytes.len() && (bytes[pos] == b'e' || bytes[pos] == b'E') {
        pos += 1;
        let exp_start = pos;
        if pos < bytes.len() && (bytes[pos] == b'+' || bytes[pos] == b'-') {
            pos += 1;
        }
        let digits_start = pos;
        while pos < bytes.len() && bytes[pos].is_ascii_digit() {
            pos += 1;
        }
        if pos == digits_start {
            return Err(Error::new(ErrorCode::Number, "invalid number"));
        }
        let exp_str = core::str::from_utf8(&bytes[exp_start..pos])
            .map_err(|_| Error::new(ErrorCode::Number, "invalid number"))?;
        parse_small_i32(exp_str)?
    } else {
        0
    };

    if pos != bytes.len() {
        return Err(Error::new(ErrorCode::Number, "invalid number"));
    }

    let frac_len = i32::try_from(frac.len())
        .map_err(|_| Error::new(ErrorCode::Exponent, "decimal exponent limit"))?;
    let exp = power
        .checked_sub(frac_len)
        .ok_or_else(|| Error::new(ErrorCode::Exponent, "decimal exponent limit"))?;
    if exp.abs() > exp_limit {
        return Err(Error::new(ErrorCode::Exponent, "decimal exponent limit"));
    }

    let mut combined = Vec::with_capacity(whole.len() + frac.len());
    combined.extend_from_slice(whole);
    combined.extend_from_slice(frac);

    let first_nz = combined.iter().position(|&b| b != b'0');
    let Some(nz) = first_nz else {
        return Ok((BigInt::zero(), if exp < 0 { exp } else { 0 }));
    };
    let sig = &combined[nz..];
    let total_digits = sig.len() + (exp.max(0) as usize);
    if total_digits > MAX_DIGITS {
        return Err(Error::new(ErrorCode::Mantissa, "mantissa limit"));
    }
    let coeff = BigInt::from_ascii_digits(negative, sig)
        .ok_or_else(|| Error::new(ErrorCode::Number, "invalid number"))?;
    if exp < 0 {
        Ok((coeff, exp))
    } else {
        Ok((coeff.mul_pow10(exp as u32), 0))
    }
}
