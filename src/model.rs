//! Immutable tag 44252 model: Measurement, Uncertainty, UnitFactor and canonical wire validation.

use std::collections::BTreeMap;
use std::fmt;

use crate::bigint::BigInt;
use crate::cbor::{decode_with_options, encode, CborValue, DecodeLimits};
use crate::decimal::{Decimal, MAX_DOCUMENT_EXPONENT};
use crate::errors::{Error, ErrorCode, Result};
use crate::json::{from_json_value, to_json_string, ReadingMode};
use crate::registry::{NamedUnit, UnitRegistry};
use crate::text::{parse_tag, render_tag};
use crate::units::{Distribution, Prefix};

/// IANA-registered CBOR tag number for a Metrological CBOR value (`0xACDC`).
pub const METROLOGICAL_TAG: u64 = 44252;

/// Exponent of a factor in a compound unit expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnitExponent {
    Int(i64),
    Rational(i64, u64),
}

impl UnitExponent {
    pub fn int(n: i64) -> Result<Self> {
        if n == 0 {
            return Err(Error::new(ErrorCode::Unit, "unit exponent must not be zero"));
        }
        Ok(Self::Int(n))
    }

    pub fn rational(numerator: i64, denominator: u64) -> Result<Self> {
        if numerator == 0 || denominator <= 1 || gcd_u64(numerator.unsigned_abs(), denominator) != 1
        {
            return Err(Error::new(ErrorCode::Unit, "noncanonical rational"));
        }
        Ok(Self::Rational(numerator, denominator))
    }

    pub fn is_one(self) -> bool {
        matches!(self, Self::Int(1))
    }

    pub(crate) fn to_cbor(self) -> CborValue {
        match self {
            Self::Int(n) => CborValue::Int(BigInt::from_i64(n)),
            Self::Rational(n, d) => CborValue::Array(vec![
                CborValue::Int(BigInt::from_i64(n)),
                CborValue::Int(BigInt::from_u64(d)),
            ]),
        }
    }
}

pub(crate) fn gcd_u64(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

/// One `[named-unit, exponent]` factor in a product of powers.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct UnitFactor {
    pub unit: NamedUnit,
    pub exponent: UnitExponent,
}

impl UnitFactor {
    pub fn new(unit: impl Into<NamedUnit>, exponent: UnitExponent) -> Self {
        Self {
            unit: unit.into(),
            exponent,
        }
    }

    pub fn unit(unit: impl Into<NamedUnit>) -> Self {
        Self {
            unit: unit.into(),
            exponent: UnitExponent::Int(1),
        }
    }

    pub(crate) fn to_cbor(&self) -> CborValue {
        CborValue::Array(vec![
            CborValue::Int(BigInt::from_u64(self.unit.id() as u64)),
            self.exponent.to_cbor(),
        ])
    }
}

/// Either a single named unit or a non-empty product of powers.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum UnitExpr {
    Named(NamedUnit),
    Product(Vec<UnitFactor>),
}

impl UnitExpr {
    pub fn named(unit: impl Into<NamedUnit>) -> Self {
        Self::Named(unit.into())
    }

    pub fn product(factors: Vec<UnitFactor>) -> Result<Self> {
        if factors.is_empty() {
            return Err(Error::new(ErrorCode::Unit, "empty product"));
        }
        if factors.len() == 1 && factors[0].exponent.is_one() {
            return Err(Error::new(ErrorCode::Unit, "redundant unit product"));
        }
        Ok(Self::Product(factors))
    }

    pub(crate) fn to_cbor(&self) -> CborValue {
        match self {
            Self::Named(u) => CborValue::Int(BigInt::from_u64(u.id() as u64)),
            Self::Product(factors) => CborValue::Array(factors.iter().map(|f| f.to_cbor()).collect()),
        }
    }

    pub(crate) fn contains_celsius(&self) -> bool {
        match self {
            Self::Named(u) => u.is_celsius(),
            Self::Product(factors) => factors.iter().any(|f| f.unit.is_celsius()),
        }
    }

    pub(crate) fn validate_against(&self, registry: &UnitRegistry) -> Result<()> {
        match self {
            Self::Named(u) => {
                let reg_u = registry.by_id(u.id() as u64)?;
                if reg_u != u {
                    return Err(Error::new(ErrorCode::Unit, "unit does not match registry"));
                }
                Ok(())
            }
            Self::Product(factors) => {
                if factors.is_empty() {
                    return Err(Error::new(ErrorCode::Unit, "empty product"));
                }
                if factors.len() == 1 && factors[0].exponent.is_one() {
                    return Err(Error::new(ErrorCode::Unit, "redundant unit product"));
                }
                for f in factors {
                    let reg_u = registry.by_id(f.unit.id() as u64)?;
                    if reg_u != &f.unit {
                        return Err(Error::new(ErrorCode::Unit, "unit does not match registry"));
                    }
                    match f.exponent {
                        UnitExponent::Int(0) => {
                            return Err(Error::new(ErrorCode::Unit, "invalid power"));
                        }
                        UnitExponent::Rational(n, d)
                            if n == 0 || d <= 1 || gcd_u64(n.unsigned_abs(), d) != 1 =>
                        {
                            return Err(Error::new(ErrorCode::Unit, "noncanonical rational"));
                        }
                        _ => {}
                    }
                }
                Ok(())
            }
        }
    }
}

impl From<crate::units::Unit> for UnitExpr {
    fn from(u: crate::units::Unit) -> Self {
        Self::Named(NamedUnit::Standard(u))
    }
}

impl From<NamedUnit> for UnitExpr {
    fn from(u: NamedUnit) -> Self {
        Self::Named(u)
    }
}

/// GUM measurement uncertainty in the reading's unit and prefix (spec §3.4).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Uncertainty {
    magnitude: Decimal,
    coverage_factor: Option<Decimal>,
    coverage_probability: Option<Decimal>,
    distribution: Option<Distribution>,
    degrees_of_freedom: Option<Decimal>,
}

impl Uncertainty {
    /// Construct a bare standard uncertainty (`k` implicit 1).
    pub fn standard(magnitude: Decimal) -> Result<Self> {
        Self::new(magnitude, None, None, None, None)
    }

    /// Construct a validated `Uncertainty` with optional GUM statements.
    pub fn new(
        magnitude: Decimal,
        coverage_factor: Option<Decimal>,
        coverage_probability: Option<Decimal>,
        distribution: Option<Distribution>,
        degrees_of_freedom: Option<Decimal>,
    ) -> Result<Self> {
        if magnitude.is_negative() {
            return Err(Error::new(
                ErrorCode::Uncertainty,
                "uncertainty magnitude must not be negative",
            ));
        }
        if let Some(ref k) = coverage_factor {
            if !k.is_positive() {
                return Err(Error::new(
                    ErrorCode::Uncertainty,
                    "coverage factor must be positive",
                ));
            }
        }
        if let Some(ref p) = coverage_probability {
            if !p.is_valid_probability() {
                return Err(Error::new(
                    ErrorCode::Uncertainty,
                    "coverage probability must be in ]0, 1]",
                ));
            }
        }
        if let Some(ref dof) = degrees_of_freedom {
            if !dof.is_positive() {
                return Err(Error::new(
                    ErrorCode::Uncertainty,
                    "degrees of freedom must be positive",
                ));
            }
        }
        Ok(Self {
            magnitude,
            coverage_factor,
            coverage_probability,
            distribution,
            degrees_of_freedom,
        })
    }

    pub fn magnitude(&self) -> &Decimal {
        &self.magnitude
    }

    pub fn coverage_factor(&self) -> Option<&Decimal> {
        self.coverage_factor.as_ref()
    }

    pub fn coverage_probability(&self) -> Option<&Decimal> {
        self.coverage_probability.as_ref()
    }

    pub fn distribution(&self) -> Option<Distribution> {
        self.distribution
    }

    pub fn degrees_of_freedom(&self) -> Option<&Decimal> {
        self.degrees_of_freedom.as_ref()
    }

    pub fn with_coverage_factor(mut self, k: Decimal) -> Result<Self> {
        if !k.is_positive() {
            return Err(Error::new(
                ErrorCode::Uncertainty,
                "coverage factor must be positive",
            ));
        }
        self.coverage_factor = Some(k);
        Ok(self)
    }

    pub fn with_coverage_probability(mut self, p: Decimal) -> Result<Self> {
        if !p.is_valid_probability() {
            return Err(Error::new(
                ErrorCode::Uncertainty,
                "coverage probability must be in ]0, 1]",
            ));
        }
        self.coverage_probability = Some(p);
        Ok(self)
    }

    pub fn with_distribution(mut self, dist: Distribution) -> Self {
        self.distribution = Some(dist);
        self
    }

    pub fn with_degrees_of_freedom(mut self, dof: Decimal) -> Result<Self> {
        if !dof.is_positive() {
            return Err(Error::new(
                ErrorCode::Uncertainty,
                "degrees of freedom must be positive",
            ));
        }
        self.degrees_of_freedom = Some(dof);
        Ok(self)
    }

    pub(crate) fn to_cbor(&self) -> CborValue {
        let mut entries: Vec<(CborValue, CborValue)> = Vec::with_capacity(5);
        entries.push((
            CborValue::Int(BigInt::from_u64(1)),
            CborValue::from_decimal(&self.magnitude),
        ));
        if let Some(ref k) = self.coverage_factor {
            entries.push((
                CborValue::Int(BigInt::from_u64(2)),
                CborValue::from_decimal(k),
            ));
        }
        if let Some(ref p) = self.coverage_probability {
            entries.push((
                CborValue::Int(BigInt::from_u64(3)),
                CborValue::from_decimal(p),
            ));
        }
        if let Some(d) = self.distribution {
            entries.push((
                CborValue::Int(BigInt::from_u64(4)),
                CborValue::Int(BigInt::from_u64(d.id() as u64)),
            ));
        }
        if let Some(ref dof) = self.degrees_of_freedom {
            entries.push((
                CborValue::Int(BigInt::from_u64(5)),
                CborValue::from_decimal(dof),
            ));
        }
        if entries.len() == 1 {
            entries.pop().unwrap().1
        } else {
            CborValue::Map(entries)
        }
    }

    pub(crate) fn from_cbor(value: &CborValue) -> Result<Self> {
        match value {
            CborValue::Map(entries) => {
                if entries.len() <= 1 {
                    return Err(Error::new(ErrorCode::Uncertainty, "invalid uncertainty"));
                }
                let mut map: BTreeMap<u64, &CborValue> = BTreeMap::new();
                for (k, v) in entries {
                    let CborValue::Int(ki) = k else {
                        return Err(Error::new(ErrorCode::Uncertainty, "unknown statement"));
                    };
                    let key = ki
                        .to_u64()
                        .ok_or_else(|| Error::new(ErrorCode::Uncertainty, "unknown statement"))?;
                    if !(1..=5).contains(&key) {
                        return Err(Error::new(ErrorCode::Uncertainty, "unknown statement"));
                    }
                    if map.insert(key, v).is_some() {
                        return Err(Error::new(
                            ErrorCode::DuplicateKey,
                            "duplicate uncertainty key",
                        ));
                    }
                }
                let mag_val = map
                    .get(&1)
                    .ok_or_else(|| Error::new(ErrorCode::Uncertainty, "missing magnitude"))?;
                let magnitude = wire_number_to_decimal(mag_val)?;
                let coverage_factor = match map.get(&2) {
                    Some(v) => Some(wire_number_to_decimal(v)?),
                    None => None,
                };
                let coverage_probability = match map.get(&3) {
                    Some(v) => Some(wire_number_to_decimal(v)?),
                    None => None,
                };
                let distribution = match map.get(&4) {
                    Some(CborValue::Int(di)) => {
                        let id = di.to_u64().ok_or_else(|| {
                            Error::new(ErrorCode::Uncertainty, "invalid distribution")
                        })?;
                        Some(Distribution::from_id(id).ok_or_else(|| {
                            Error::new(ErrorCode::Uncertainty, "invalid distribution")
                        })?)
                    }
                    Some(_) => {
                        return Err(Error::new(ErrorCode::Uncertainty, "invalid distribution"));
                    }
                    None => None,
                };
                let degrees_of_freedom = match map.get(&5) {
                    Some(v) => Some(wire_number_to_decimal(v)?),
                    None => None,
                };
                Self::new(
                    magnitude,
                    coverage_factor,
                    coverage_probability,
                    distribution,
                    degrees_of_freedom,
                )
            }
            other => {
                let magnitude = wire_number_to_decimal(other)?;
                Self::standard(magnitude)
            }
        }
    }
}

/// An exact metrological reading (CBOR tag 44252).
///
/// Equality compares representation, including decimal scale, unit expression,
/// prefix and uncertainty statements.
#[derive(Debug, Clone)]
pub struct Measurement {
    value: Decimal,
    unit: UnitExpr,
    prefix: Prefix,
    uncertainty: Option<Uncertainty>,
    registry: UnitRegistry,
}

impl PartialEq for Measurement {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
            && self.unit == other.unit
            && self.prefix == other.prefix
            && self.uncertainty == other.uncertainty
    }
}

impl Eq for Measurement {}

impl Measurement {
    pub fn new(
        value: Decimal,
        unit: impl Into<UnitExpr>,
        prefix: Prefix,
        uncertainty: Option<Uncertainty>,
    ) -> Result<Self> {
        Self::with_registry(
            value,
            unit,
            prefix,
            uncertainty,
            UnitRegistry::standard().clone(),
        )
    }

    pub fn with_registry(
        value: Decimal,
        unit: impl Into<UnitExpr>,
        prefix: Prefix,
        uncertainty: Option<Uncertainty>,
        registry: UnitRegistry,
    ) -> Result<Self> {
        let unit = unit.into();
        unit.validate_against(&registry)?;
        Ok(Self {
            value,
            unit,
            prefix,
            uncertainty,
            registry,
        })
    }

    pub fn value(&self) -> &Decimal {
        &self.value
    }

    pub fn unit(&self) -> &UnitExpr {
        &self.unit
    }

    pub fn prefix(&self) -> Prefix {
        self.prefix
    }

    pub fn uncertainty(&self) -> Option<&Uncertainty> {
        self.uncertainty.as_ref()
    }

    pub fn registry(&self) -> &UnitRegistry {
        &self.registry
    }

    pub fn to_tag(&self) -> CborValue {
        let mut fields = Vec::with_capacity(4);
        fields.push(CborValue::from_decimal(&self.value));
        fields.push(self.unit.to_cbor());
        if self.prefix != Prefix::None || self.uncertainty.is_some() {
            fields.push(CborValue::Int(BigInt::from_i64(self.prefix.exponent() as i64)));
        }
        if let Some(ref unc) = self.uncertainty {
            fields.push(unc.to_cbor());
        }
        CborValue::Tag(METROLOGICAL_TAG, Box::new(CborValue::Array(fields)))
    }

    pub fn from_tag(item: &CborValue) -> Result<Self> {
        Self::from_tag_with_registry(item, UnitRegistry::standard())
    }

    pub fn from_tag_with_registry(item: &CborValue, registry: &UnitRegistry) -> Result<Self> {
        let CborValue::Tag(tag_num, inner) = item else {
            return Err(Error::new(ErrorCode::Reading, "expected tag 44252"));
        };
        if *tag_num != METROLOGICAL_TAG {
            return Err(Error::new(ErrorCode::Reading, "expected tag 44252"));
        }
        let CborValue::Array(fields) = inner.as_ref() else {
            return Err(Error::new(ErrorCode::Reading, "tag content must be an array"));
        };
        if !(2..=4).contains(&fields.len()) {
            return Err(Error::new(ErrorCode::Reading, "wrong reading arity"));
        }

        let value = wire_number_to_decimal(&fields[0])?;
        let unit = parse_wire_unit(&fields[1], registry)?;
        let prefix = if fields.len() >= 3 {
            let CborValue::Int(pi) = &fields[2] else {
                return Err(Error::new(ErrorCode::Prefix, "invalid prefix"));
            };
            let exp = pi
                .to_i64()
                .ok_or_else(|| Error::new(ErrorCode::Prefix, "invalid prefix"))?;
            let p = Prefix::from_exponent(exp)
                .ok_or_else(|| Error::new(ErrorCode::Prefix, "invalid prefix"))?;
            if fields.len() == 3 && p == Prefix::None {
                return Err(Error::new(ErrorCode::Prefix, "redundant prefix zero"));
            }
            p
        } else {
            Prefix::None
        };
        let uncertainty = if fields.len() == 4 {
            Some(Uncertainty::from_cbor(&fields[3])?)
        } else {
            None
        };

        Ok(Self {
            value,
            unit,
            prefix,
            uncertainty,
            registry: registry.clone(),
        })
    }

    pub fn parse(text: &str) -> Result<Self> {
        Self::parse_with_registry(text, UnitRegistry::standard())
    }

    pub fn parse_with_registry(text: &str, registry: &UnitRegistry) -> Result<Self> {
        let tag = parse_tag(text, registry)?;
        Self::from_tag_with_registry(&tag, registry)
    }

    pub fn to_text(&self) -> String {
        render_tag(&self.to_tag(), &self.registry).expect("validated Measurement always renders")
    }

    pub fn to_cbor(&self) -> Result<Vec<u8>> {
        encode(&self.to_tag())
    }

    pub fn from_cbor(data: &[u8]) -> Result<Self> {
        Self::from_cbor_with_options(data, &DecodeLimits::DEFAULT, true, UnitRegistry::standard())
    }

    pub fn from_cbor_with_options(
        data: &[u8],
        limits: &DecodeLimits,
        deterministic: bool,
        registry: &UnitRegistry,
    ) -> Result<Self> {
        let item = decode_with_options(data, limits, deterministic)?;
        Self::from_tag_with_registry(&item, registry)
    }

    /// Return the JSON string literal for this reading.
    pub fn to_json(&self) -> String {
        to_json_string(&self.to_text())
    }

    /// Parse a measurement from a quoted JSON string literal.
    pub fn from_json(text: &str) -> Result<Self> {
        Self::from_json_with_options(text, &DecodeLimits::DEFAULT, UnitRegistry::standard())
    }

    pub fn from_json_with_options(
        text: &str,
        limits: &DecodeLimits,
        registry: &UnitRegistry,
    ) -> Result<Self> {
        let val = from_json_value(text, ReadingMode::None, limits, registry)?;
        let CborValue::Text(s) = val else {
            return Err(Error::new(ErrorCode::Json, "expected a JSON string"));
        };
        Self::parse_with_registry(&s, registry)
    }

    /// Rescale the value and reported uncertainty magnitude to a different SI prefix
    /// without rounding. Rejects affine units (`°C`).
    pub fn to_prefix(&self, prefix: Prefix) -> Result<Self> {
        if prefix == self.prefix {
            return Ok(self.clone());
        }
        if self.unit.contains_celsius() {
            return Err(Error::new(ErrorCode::Unit, "ambiguous Celsius conversion"));
        }
        let shift = (self.prefix.exponent() as i32) - (prefix.exponent() as i32);
        let new_val = self.value.rescale(shift)?;
        let new_unc = match &self.uncertainty {
            Some(u) => Some(Uncertainty::new(
                u.magnitude.rescale(shift)?,
                u.coverage_factor.clone(),
                u.coverage_probability.clone(),
                u.distribution,
                u.degrees_of_freedom.clone(),
            )?),
            None => None,
        };
        Ok(Self {
            value: new_val,
            unit: self.unit.clone(),
            prefix,
            uncertainty: new_unc,
            registry: self.registry.clone(),
        })
    }
}

impl fmt::Display for Measurement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_text())
    }
}

/// Validate a low-level tag 44252 `CborValue` and normalize symbolic units to numeric IDs.
pub fn canonical(item: &CborValue, registry: &UnitRegistry) -> Result<CborValue> {
    let m = Measurement::from_tag_with_registry(item, registry)?;
    Ok(m.to_tag())
}

/// Extract `(coefficient, exponent)` from a wire integer or tag 4 decimal fraction.
pub(crate) fn extract_wire_decimal_parts(
    value: &CborValue,
    document: bool,
) -> Result<(BigInt, i32)> {
    match value {
        CborValue::Int(n) => Ok((n.clone(), 0)),
        CborValue::Tag(4, inner) => {
            let CborValue::Array(items) = inner.as_ref() else {
                return Err(Error::new(ErrorCode::Number, "expected decimal"));
            };
            if items.len() != 2 {
                return Err(Error::new(ErrorCode::Number, "expected decimal"));
            }
            let (CborValue::Int(exp_bi), CborValue::Int(coeff)) = (&items[0], &items[1]) else {
                return Err(Error::new(ErrorCode::Number, "invalid decimal components"));
            };
            let exp_i64 = exp_bi
                .to_i64()
                .ok_or_else(|| Error::new(ErrorCode::Exponent, "invalid exponent"))?;
            let exp = i32::try_from(exp_i64)
                .map_err(|_| Error::new(ErrorCode::Exponent, "invalid exponent"))?;
            if document {
                if !(-MAX_DOCUMENT_EXPONENT..=MAX_DOCUMENT_EXPONENT).contains(&exp) {
                    return Err(Error::new(ErrorCode::Exponent, "invalid exponent"));
                }
            } else if !(-crate::decimal::MAX_EXPONENT..0).contains(&exp) {
                return Err(Error::new(ErrorCode::Exponent, "invalid exponent"));
            }
            Ok((coeff.clone(), exp))
        }
        _ => Err(Error::new(ErrorCode::Number, "expected decimal")),
    }
}

pub(crate) fn wire_number_to_decimal(value: &CborValue) -> Result<Decimal> {
    match value {
        CborValue::Int(n) => Decimal::from_int(n.clone()),
        CborValue::Tag(4, _) => {
            let (coeff, exp) = extract_wire_decimal_parts(value, false)?;
            Decimal::from_wire_fraction(coeff, exp)
        }
        _ => Err(Error::new(ErrorCode::Number, "expected decimal")),
    }
}

fn parse_wire_named_unit(value: &CborValue, registry: &UnitRegistry) -> Result<NamedUnit> {
    match value {
        CborValue::Int(n) => {
            let id = n
                .to_u64()
                .ok_or_else(|| Error::new(ErrorCode::Unit, "unknown unit ID"))?;
            Ok(registry.by_id(id)?.clone())
        }
        CborValue::Text(s) => Ok(registry.by_symbol(s)?.clone()),
        _ => Err(Error::new(ErrorCode::Unit, "invalid unit")),
    }
}

fn parse_wire_unit(value: &CborValue, registry: &UnitRegistry) -> Result<UnitExpr> {
    match value {
        CborValue::Array(factors_raw) => {
            if factors_raw.is_empty() {
                return Err(Error::new(ErrorCode::Unit, "empty product"));
            }
            let mut factors = Vec::with_capacity(factors_raw.len());
            for factor_val in factors_raw {
                let CborValue::Array(pair) = factor_val else {
                    return Err(Error::new(ErrorCode::Unit, "invalid factor"));
                };
                if pair.len() != 2 {
                    return Err(Error::new(ErrorCode::Unit, "invalid factor"));
                }
                let unit = parse_wire_named_unit(&pair[0], registry)?;
                let exponent = match &pair[1] {
                    CborValue::Int(pi) => {
                        let p = pi
                            .to_i64()
                            .ok_or_else(|| Error::new(ErrorCode::Unit, "invalid power"))?;
                        UnitExponent::int(p)?
                    }
                    CborValue::Array(rat) => {
                        if rat.len() != 2 {
                            return Err(Error::new(ErrorCode::Unit, "invalid rational"));
                        }
                        let (CborValue::Int(num_bi), CborValue::Int(den_bi)) = (&rat[0], &rat[1])
                        else {
                            return Err(Error::new(ErrorCode::Unit, "invalid rational"));
                        };
                        let n = num_bi
                            .to_i64()
                            .ok_or_else(|| Error::new(ErrorCode::Unit, "invalid rational"))?;
                        let d = den_bi
                            .to_u64()
                            .ok_or_else(|| Error::new(ErrorCode::Unit, "noncanonical rational"))?;
                        UnitExponent::rational(n, d)?
                    }
                    _ => return Err(Error::new(ErrorCode::Unit, "invalid power")),
                };
                factors.push(UnitFactor { unit, exponent });
            }
            UnitExpr::product(factors)
        }
        other => Ok(UnitExpr::Named(parse_wire_named_unit(other, registry)?)),
    }
}
