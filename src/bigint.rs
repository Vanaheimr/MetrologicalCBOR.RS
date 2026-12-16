//! Exact arbitrary-precision signed integer (`BigInt`), zero external dependencies.

use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;
use core::ops::{Add, Mul, Neg, Sub};

/// Arbitrary-precision signed integer stored in sign-magnitude form with
/// little-endian base-2^32 limbs.
///
/// Invariants:
/// - Zero always has `sign == 0` and `limbs.is_empty()`.
/// - Non-zero values have `sign == 1` or `sign == -1` and `limbs.last() != Some(&0)`.
#[derive(Clone, Eq, PartialEq, Hash, Default)]
pub struct BigInt {
    sign: i8,
    limbs: Vec<u32>,
}

impl BigInt {
    pub const fn zero() -> Self {
        Self {
            sign: 0,
            limbs: Vec::new(),
        }
    }

    pub fn from_u64(v: u64) -> Self {
        if v == 0 {
            return Self::zero();
        }
        let lo = v as u32;
        let hi = (v >> 32) as u32;
        let limbs = if hi == 0 { vec![lo] } else { vec![lo, hi] };
        Self { sign: 1, limbs }
    }

    pub fn from_i64(v: i64) -> Self {
        if v == 0 {
            return Self::zero();
        }
        let mag = v.unsigned_abs();
        let mut r = Self::from_u64(mag);
        if v < 0 {
            r.sign = -1;
        }
        r
    }

    pub fn from_u128(v: u128) -> Self {
        if v == 0 {
            return Self::zero();
        }
        let mut x = v;
        let mut limbs = Vec::with_capacity(4);
        while x != 0 {
            limbs.push(x as u32);
            x >>= 32;
        }
        Self { sign: 1, limbs }
    }

    pub fn from_i128(v: i128) -> Self {
        if v == 0 {
            return Self::zero();
        }
        let mut r = Self::from_u128(v.unsigned_abs());
        if v < 0 {
            r.sign = -1;
        }
        r
    }

    pub fn is_zero(&self) -> bool {
        self.sign == 0
    }

    pub fn is_negative(&self) -> bool {
        self.sign < 0
    }

    pub fn is_positive(&self) -> bool {
        self.sign > 0
    }

    pub fn abs(&self) -> Self {
        if self.sign < 0 {
            Self {
                sign: 1,
                limbs: self.limbs.clone(),
            }
        } else {
            self.clone()
        }
    }

    pub fn to_u64(&self) -> Option<u64> {
        if self.sign < 0 {
            return None;
        }
        match self.limbs.as_slice() {
            [] => Some(0),
            [lo] => Some(*lo as u64),
            [lo, hi] => Some((*lo as u64) | ((*hi as u64) << 32)),
            _ => None,
        }
    }

    pub fn to_i64(&self) -> Option<i64> {
        if self.sign == 0 {
            return Some(0);
        }
        let mag = match self.limbs.as_slice() {
            [lo] => *lo as u64,
            [lo, hi] => (*lo as u64) | ((*hi as u64) << 32),
            _ => return None,
        };
        if self.sign > 0 {
            i64::try_from(mag).ok()
        } else if mag == (i64::MAX as u64) + 1 {
            Some(i64::MIN)
        } else if mag <= i64::MAX as u64 {
            Some(-(mag as i64))
        } else {
            None
        }
    }

    pub fn to_i128(&self) -> Option<i128> {
        if self.sign == 0 {
            return Some(0);
        }
        if self.limbs.len() > 4 {
            return None;
        }
        let mut mag: u128 = 0;
        for (i, &limb) in self.limbs.iter().enumerate() {
            mag |= (limb as u128) << (32 * i);
        }
        if self.sign > 0 {
            i128::try_from(mag).ok()
        } else if mag == (i128::MAX as u128) + 1 {
            Some(i128::MIN)
        } else if mag <= i128::MAX as u128 {
            Some(-(mag as i128))
        } else {
            None
        }
    }

    /// Number of bits needed to represent the magnitude (0 for zero).
    pub fn bit_len(&self) -> usize {
        match self.limbs.last() {
            None => 0,
            Some(&top) => (self.limbs.len() - 1) * 32 + (32 - top.leading_zeros() as usize),
        }
    }

    /// Construct a non-negative `BigInt` from big-endian unsigned bytes.
    pub fn from_be_bytes_unsigned(bytes: &[u8]) -> Self {
        let first_nz = match bytes.iter().position(|&b| b != 0) {
            Some(idx) => idx,
            None => return Self::zero(),
        };
        let slice = &bytes[first_nz..];
        let mut limbs = Vec::with_capacity(slice.len().div_ceil(4));
        let mut i = slice.len();
        while i > 0 {
            let start = i.saturating_sub(4);
            let mut val: u32 = 0;
            for &b in &slice[start..i] {
                val = (val << 8) | (b as u32);
            }
            limbs.push(val);
            i = start;
        }
        let mut r = Self { sign: 1, limbs };
        r.normalize();
        r
    }

    /// Construct a negative `BigInt` from CBOR tag 3 big-endian magnitude `n`,
    /// representing `-1 - n`.
    pub fn from_cbor_neg_be_bytes(bytes: &[u8]) -> Self {
        let mut mag = Self::from_be_bytes_unsigned(bytes);
        add_u32_in_place(&mut mag.limbs, 1);
        mag.sign = -1;
        mag.normalize();
        mag
    }

    /// Construct a negative `BigInt` from CBOR major type 1 argument `n`,
    /// representing `-1 - n`.
    pub fn from_cbor_neg_u64(n: u64) -> Self {
        if let Some(mag) = n.checked_add(1) {
            let mut r = Self::from_u64(mag);
            r.sign = -1;
            r
        } else {
            // n == u64::MAX => value is -2^64
            Self {
                sign: -1,
                limbs: vec![0, 0, 1],
            }
        }
    }

    /// Return minimal big-endian unsigned bytes for the magnitude (empty for 0).
    pub fn to_be_bytes_unsigned(&self) -> Vec<u8> {
        if self.limbs.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(self.limbs.len() * 4);
        for &limb in self.limbs.iter().rev() {
            out.extend_from_slice(&limb.to_be_bytes());
        }
        let first_nz = out.iter().position(|&b| b != 0).unwrap_or(out.len());
        out.drain(..first_nz);
        out
    }

    /// For a negative `BigInt` `v`, return `|v| - 1` (the CBOR negative argument `~v = -1 - v`).
    pub fn cbor_neg_magnitude(&self) -> Self {
        debug_assert!(self.sign < 0);
        let mut limbs = self.limbs.clone();
        sub_u32_in_place(&mut limbs, 1);
        let mut r = Self { sign: 1, limbs };
        r.normalize();
        r
    }

    /// Parse an unsigned ASCII decimal digit sequence with a sign flag.
    pub fn from_ascii_digits(negative: bool, digits: &[u8]) -> Option<Self> {
        if digits.is_empty() || !digits.iter().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let first_nz = match digits.iter().position(|&b| b != b'0') {
            Some(idx) => idx,
            None => return Some(Self::zero()),
        };
        let slice = &digits[first_nz..];
        let mut limbs: Vec<u32> = Vec::new();
        for chunk in slice.chunks(9) {
            let mut pow: u32 = 1;
            let mut val: u32 = 0;
            for &b in chunk {
                pow *= 10;
                val = val * 10 + (b - b'0') as u32;
            }
            mul_add_u32_in_place(&mut limbs, pow, val);
        }
        let mut r = Self {
            sign: if negative { -1 } else { 1 },
            limbs,
        };
        r.normalize();
        Some(r)
    }

    /// Multiply this integer by `10^exp`.
    pub fn mul_pow10(&self, mut exp: u32) -> Self {
        if self.is_zero() || exp == 0 {
            return self.clone();
        }
        let mut limbs = self.limbs.clone();
        while exp >= 9 {
            mul_add_u32_in_place(&mut limbs, 1_000_000_000, 0);
            exp -= 9;
        }
        if exp > 0 {
            let pow = 10u32.pow(exp);
            mul_add_u32_in_place(&mut limbs, pow, 0);
        }
        let mut r = Self {
            sign: self.sign,
            limbs,
        };
        r.normalize();
        r
    }

    /// Decimal digits of the magnitude (always `"0"` for zero).
    pub fn to_abs_decimal_string(&self) -> String {
        if self.is_zero() {
            return "0".to_string();
        }
        let mut work = self.limbs.clone();
        let mut chunks: Vec<u32> = Vec::new();
        while !work.is_empty() {
            let rem = div_u32_in_place(&mut work, 1_000_000_000);
            chunks.push(rem);
        }
        let mut out = String::with_capacity(chunks.len() * 9);
        if let Some(&top) = chunks.last() {
            use core::fmt::Write;
            let _ = write!(out, "{top}");
            for &chunk in chunks[..chunks.len() - 1].iter().rev() {
                let _ = write!(out, "{chunk:09}");
            }
        }
        out
    }

    /// True when the integer is even (including 0).
    pub fn is_even(&self) -> bool {
        self.limbs.first().map_or(true, |&lo| (lo & 1) == 0)
    }

    /// Exact truncated division returning `(quotient, remainder)` where
    /// `self == quotient * divisor + remainder`, `|remainder| < |divisor|`,
    /// and `remainder` has the same sign as `self` (or is zero).
    ///
    /// Returns `None` if `divisor` is zero.
    pub fn div_rem(&self, divisor: &Self) -> Option<(Self, Self)> {
        if divisor.is_zero() {
            return None;
        }
        if self.is_zero() {
            return Some((Self::zero(), Self::zero()));
        }
        let (q_limbs, r_limbs) = div_rem_limbs(&self.limbs, &divisor.limbs);
        let mut q = Self {
            sign: if q_limbs.is_empty() {
                0
            } else {
                self.sign * divisor.sign
            },
            limbs: q_limbs,
        };
        q.normalize();
        let mut r = Self {
            sign: if r_limbs.is_empty() { 0 } else { self.sign },
            limbs: r_limbs,
        };
        r.normalize();
        Some((q, r))
    }

    /// Compare `|self|` against `10^k` without computing `10^k`.
    pub fn cmp_abs_pow10(&self, k: u32) -> Ordering {
        if self.is_zero() {
            return Ordering::Less;
        }
        let s = self.to_abs_decimal_string();
        let target_len = (k as usize).saturating_add(1);
        match s.len().cmp(&target_len) {
            Ordering::Less => Ordering::Less,
            Ordering::Greater => Ordering::Greater,
            Ordering::Equal => {
                let bytes = s.as_bytes();
                if bytes[0] == b'1' && bytes[1..].iter().all(|&b| b == b'0') {
                    Ordering::Equal
                } else {
                    Ordering::Greater
                }
            }
        }
    }

    fn normalize(&mut self) {
        while self.limbs.last() == Some(&0) {
            self.limbs.pop();
        }
        if self.limbs.is_empty() {
            self.sign = 0;
        }
    }
}

fn cmp_limbs(a: &[u32], b: &[u32]) -> Ordering {
    match a.len().cmp(&b.len()) {
        Ordering::Equal => {
            for (&x, &y) in a.iter().rev().zip(b.iter().rev()) {
                match x.cmp(&y) {
                    Ordering::Equal => continue,
                    ord => return ord,
                }
            }
            Ordering::Equal
        }
        ord => ord,
    }
}

fn add_limbs(a: &[u32], b: &[u32]) -> Vec<u32> {
    let len = a.len().max(b.len());
    let mut out = Vec::with_capacity(len + 1);
    let mut carry: u64 = 0;
    for i in 0..len {
        let av = *a.get(i).unwrap_or(&0) as u64;
        let bv = *b.get(i).unwrap_or(&0) as u64;
        let sum = av + bv + carry;
        out.push(sum as u32);
        carry = sum >> 32;
    }
    if carry != 0 {
        out.push(carry as u32);
    }
    out
}

/// Requires `a >= b`.
fn sub_limbs(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut out = Vec::with_capacity(a.len());
    let mut borrow: i64 = 0;
    for (i, &av_raw) in a.iter().enumerate() {
        let av = av_raw as i64;
        let bv = *b.get(i).unwrap_or(&0) as i64;
        let diff = av - bv - borrow;
        if diff < 0 {
            out.push((diff + (1i64 << 32)) as u32);
            borrow = 1;
        } else {
            out.push(diff as u32);
            borrow = 0;
        }
    }
    while out.last() == Some(&0) {
        out.pop();
    }
    out
}

fn add_u32_in_place(limbs: &mut Vec<u32>, mut carry: u64) {
    for limb in limbs.iter_mut() {
        let sum = *limb as u64 + carry;
        *limb = sum as u32;
        carry = sum >> 32;
        if carry == 0 {
            return;
        }
    }
    if carry != 0 {
        limbs.push(carry as u32);
    }
}

fn sub_u32_in_place(limbs: &mut Vec<u32>, mut borrow: u64) {
    for limb in limbs.iter_mut() {
        let v = *limb as u64;
        if v >= borrow {
            *limb = (v - borrow) as u32;
            borrow = 0;
            break;
        } else {
            *limb = ((1u64 << 32) + v - borrow) as u32;
            borrow = 1;
        }
    }
    debug_assert_eq!(borrow, 0);
    while limbs.last() == Some(&0) {
        limbs.pop();
    }
}

fn mul_add_u32_in_place(limbs: &mut Vec<u32>, mul: u32, add: u32) {
    let m = mul as u64;
    let mut carry = add as u64;
    for limb in limbs.iter_mut() {
        let prod = (*limb as u64) * m + carry;
        *limb = prod as u32;
        carry = prod >> 32;
    }
    if carry != 0 {
        limbs.push(carry as u32);
    }
}

fn div_u32_in_place(limbs: &mut Vec<u32>, divisor: u32) -> u32 {
    let d = divisor as u64;
    let mut rem: u64 = 0;
    for limb in limbs.iter_mut().rev() {
        let cur = (rem << 32) | (*limb as u64);
        *limb = (cur / d) as u32;
        rem = cur % d;
    }
    while limbs.last() == Some(&0) {
        limbs.pop();
    }
    rem as u32
}

fn shl1_in_place(limbs: &mut Vec<u32>, bit: u32) {
    let mut carry = bit & 1;
    for limb in limbs.iter_mut() {
        let next_carry = *limb >> 31;
        *limb = (*limb << 1) | carry;
        carry = next_carry;
    }
    if carry != 0 {
        limbs.push(carry);
    }
}

fn set_bit(limbs: &mut Vec<u32>, bit_index: usize) {
    let word = bit_index / 32;
    let bit = bit_index % 32;
    if limbs.len() <= word {
        limbs.resize(word + 1, 0);
    }
    limbs[word] |= 1u32 << bit;
}

/// Exact unsigned limb division returning `(quotient, remainder)`.
/// Requires `divisor` to be non-empty.
fn div_rem_limbs(dividend: &[u32], divisor: &[u32]) -> (Vec<u32>, Vec<u32>) {
    match cmp_limbs(dividend, divisor) {
        Ordering::Less => return (Vec::new(), dividend.to_vec()),
        Ordering::Equal => return (vec![1], Vec::new()),
        Ordering::Greater => {}
    }
    if divisor.len() == 1 {
        let mut q = dividend.to_vec();
        let r = div_u32_in_place(&mut q, divisor[0]);
        let r_limbs = if r == 0 { Vec::new() } else { vec![r] };
        return (q, r_limbs);
    }

    let n_bits = (dividend.len() - 1) * 32 + (32 - dividend.last().unwrap().leading_zeros() as usize);
    let mut q: Vec<u32> = Vec::new();
    let mut r: Vec<u32> = Vec::new();

    for bit_idx in (0..n_bits).rev() {
        let bit = (dividend[bit_idx / 32] >> (bit_idx % 32)) & 1;
        shl1_in_place(&mut r, bit);
        if cmp_limbs(&r, divisor) != Ordering::Less {
            r = sub_limbs(&r, divisor);
            set_bit(&mut q, bit_idx);
        }
    }
    while q.last() == Some(&0) {
        q.pop();
    }
    while r.last() == Some(&0) {
        r.pop();
    }
    (q, r)
}

impl Ord for BigInt {
    fn cmp(&self, other: &Self) -> Ordering {
        match self.sign.cmp(&other.sign) {
            Ordering::Equal => match self.sign {
                0 => Ordering::Equal,
                1 => cmp_limbs(&self.limbs, &other.limbs),
                _ => cmp_limbs(&other.limbs, &self.limbs),
            },
            ord => ord,
        }
    }
}

impl PartialOrd for BigInt {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Neg for BigInt {
    type Output = Self;
    fn neg(mut self) -> Self::Output {
        self.sign = -self.sign;
        self
    }
}

impl Neg for &BigInt {
    type Output = BigInt;
    fn neg(self) -> Self::Output {
        BigInt {
            sign: -self.sign,
            limbs: self.limbs.clone(),
        }
    }
}

impl Add for &BigInt {
    type Output = BigInt;
    fn add(self, rhs: &BigInt) -> BigInt {
        if self.sign == 0 {
            return rhs.clone();
        }
        if rhs.sign == 0 {
            return self.clone();
        }
        if self.sign == rhs.sign {
            let mut r = BigInt {
                sign: self.sign,
                limbs: add_limbs(&self.limbs, &rhs.limbs),
            };
            r.normalize();
            r
        } else {
            match cmp_limbs(&self.limbs, &rhs.limbs) {
                Ordering::Equal => BigInt::zero(),
                Ordering::Greater => {
                    let mut r = BigInt {
                        sign: self.sign,
                        limbs: sub_limbs(&self.limbs, &rhs.limbs),
                    };
                    r.normalize();
                    r
                }
                Ordering::Less => {
                    let mut r = BigInt {
                        sign: rhs.sign,
                        limbs: sub_limbs(&rhs.limbs, &self.limbs),
                    };
                    r.normalize();
                    r
                }
            }
        }
    }
}

impl Sub for &BigInt {
    type Output = BigInt;
    fn sub(self, rhs: &BigInt) -> BigInt {
        self + &(-rhs)
    }
}

impl Mul for &BigInt {
    type Output = BigInt;
    fn mul(self, rhs: &BigInt) -> BigInt {
        if self.sign == 0 || rhs.sign == 0 {
            return BigInt::zero();
        }
        let mut out = vec![0u32; self.limbs.len() + rhs.limbs.len()];
        for (i, &a) in self.limbs.iter().enumerate() {
            let mut carry: u64 = 0;
            for (j, &b) in rhs.limbs.iter().enumerate() {
                let prod = (a as u64) * (b as u64) + (out[i + j] as u64) + carry;
                out[i + j] = prod as u32;
                carry = prod >> 32;
            }
            out[i + rhs.limbs.len()] = carry as u32;
        }
        let mut r = BigInt {
            sign: self.sign * rhs.sign,
            limbs: out,
        };
        r.normalize();
        r
    }
}

impl From<i64> for BigInt {
    fn from(v: i64) -> Self {
        Self::from_i64(v)
    }
}

impl From<u64> for BigInt {
    fn from(v: u64) -> Self {
        Self::from_u64(v)
    }
}

impl From<i128> for BigInt {
    fn from(v: i128) -> Self {
        Self::from_i128(v)
    }
}

impl From<u128> for BigInt {
    fn from(v: u128) -> Self {
        Self::from_u128(v)
    }
}

impl From<i32> for BigInt {
    fn from(v: i32) -> Self {
        Self::from_i64(v as i64)
    }
}

impl From<u32> for BigInt {
    fn from(v: u32) -> Self {
        Self::from_u64(v as u64)
    }
}

impl fmt::Display for BigInt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.sign < 0 {
            f.write_str("-")?;
        }
        f.write_str(&self.to_abs_decimal_string())
    }
}

impl fmt::Debug for BigInt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "BigInt({self})")
    }
}
