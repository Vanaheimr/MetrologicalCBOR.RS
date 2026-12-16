//! Typed document conversion for nested metering records.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;

use crate::bigint::BigInt;
use crate::cbor::{decode_with_options, encode, CborValue, DecodeLimits};
use crate::decimal::{Decimal, MAX_DIGITS, MAX_EXPONENT};
use crate::errors::{Error, ErrorCode, Result};
use crate::json::{
    from_json_value_with_policy, to_json_with_options, ReadingMode, ReadingPolicy, ToJsonOptions,
};
use crate::model::{extract_wire_decimal_parts, Measurement, METROLOGICAL_TAG};
use crate::registry::UnitRegistry;

/// A node in a typed metering document tree.
#[derive(Debug, Clone, PartialEq)]
pub enum DocumentValue {
    Null,
    Bool(bool),
    Int(BigInt),
    Decimal(Decimal),
    Float(f64),
    Bytes(Vec<u8>),
    Text(String),
    Measurement(Measurement),
    Array(Vec<DocumentValue>),
    Map(Vec<(DocumentKey, DocumentValue)>),
    Tag(u64, Box<CborValue>),
}

/// Key in a typed document map (text or integer).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum DocumentKey {
    Text(String),
    Int(BigInt),
}

/// A mutable tree of typed values, measurements and exact decimals.
#[derive(Debug, Clone)]
pub struct Document {
    pub data: DocumentValue,
    registry: UnitRegistry,
}

impl Document {
    pub fn new(data: DocumentValue) -> Self {
        Self {
            data,
            registry: UnitRegistry::new(),
        }
    }

    pub fn with_registry(data: DocumentValue, registry: UnitRegistry) -> Self {
        Self { data, registry }
    }

    pub fn registry(&self) -> &UnitRegistry {
        &self.registry
    }

    pub fn from_json(text: &str, mode: ReadingMode) -> Result<Self> {
        let reg = UnitRegistry::new();
        Self::from_json_with_policy(text, mode.into(), &DecodeLimits::DEFAULT, &reg)
    }

    pub fn from_json_with_options(
        text: &str,
        mode: ReadingMode,
        limits: &DecodeLimits,
        registry: &UnitRegistry,
    ) -> Result<Self> {
        Self::from_json_with_policy(text, mode.into(), limits, registry)
    }

    pub fn from_json_with_policy(
        text: &str,
        policy: ReadingPolicy<'_>,
        limits: &DecodeLimits,
        registry: &UnitRegistry,
    ) -> Result<Self> {
        let raw = from_json_value_with_policy(text, policy, limits, registry)?;
        let data = read_doc_value(&raw, registry)?;
        Ok(Self {
            data,
            registry: registry.clone(),
        })
    }

    pub fn from_cbor(data: &[u8]) -> Result<Self> {
        let reg = UnitRegistry::new();
        Self::from_cbor_with_options(data, &DecodeLimits::DEFAULT, true, &reg)
    }

    pub fn from_cbor_with_options(
        data: &[u8],
        limits: &DecodeLimits,
        deterministic: bool,
        registry: &UnitRegistry,
    ) -> Result<Self> {
        let raw = decode_with_options(data, limits, deterministic)?;
        let value = read_doc_value(&raw, registry)?;
        Ok(Self {
            data: value,
            registry: registry.clone(),
        })
    }

    pub fn to_cbor(&self) -> Result<Vec<u8>> {
        let raw = write_doc_value(&self.data, &self.registry)?;
        encode(&raw)
    }

    pub fn to_json(&self) -> Result<String> {
        self.to_json_with_options(&ToJsonOptions::default())
    }

    pub fn to_json_with_options(&self, options: &ToJsonOptions) -> Result<String> {
        let raw = write_doc_value(&self.data, &self.registry)?;
        to_json_with_options(&raw, options, &self.registry)
    }
}

fn read_doc_value(item: &CborValue, registry: &UnitRegistry) -> Result<DocumentValue> {
    match item {
        CborValue::Null => Ok(DocumentValue::Null),
        CborValue::Bool(b) => Ok(DocumentValue::Bool(*b)),
        CborValue::Int(n) => Ok(DocumentValue::Int(n.clone())),
        CborValue::Float(f) => Ok(DocumentValue::Float(*f)),
        CborValue::Bytes(b) => Ok(DocumentValue::Bytes(b.clone())),
        CborValue::Text(s) => Ok(DocumentValue::Text(s.clone())),
        CborValue::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for v in items {
                out.push(read_doc_value(v, registry)?);
            }
            Ok(DocumentValue::Array(out))
        }
        CborValue::Map(entries) => {
            let mut out = Vec::with_capacity(entries.len());
            for (k, v) in entries {
                let key = match k {
                    CborValue::Text(s) => DocumentKey::Text(s.clone()),
                    CborValue::Int(n) => DocumentKey::Int(n.clone()),
                    _ => return Err(Error::new(ErrorCode::Cbor, "unsupported document key")),
                };
                out.push((key, read_doc_value(v, registry)?));
            }
            Ok(DocumentValue::Map(out))
        }
        CborValue::Tag(METROLOGICAL_TAG, _) => Ok(DocumentValue::Measurement(
            Measurement::from_tag_with_registry(item, registry)?,
        )),
        CborValue::Tag(4, inner) => {
            let (coeff, exp) = extract_wire_decimal_parts(item, true)?;
            if (-MAX_EXPONENT..0).contains(&exp)
                && coeff.cmp_abs_pow10(MAX_DIGITS as u32) == Ordering::Less
            {
                Ok(DocumentValue::Decimal(Decimal::from_wire_fraction(
                    coeff, exp,
                )?))
            } else {
                Ok(DocumentValue::Tag(4, inner.clone()))
            }
        }
        CborValue::Tag(num, inner) => Ok(DocumentValue::Tag(*num, inner.clone())),
        CborValue::Undefined | CborValue::Simple(_) => {
            Err(Error::new(ErrorCode::Cbor, "unsupported simple value"))
        }
    }
}

fn write_doc_value(item: &DocumentValue, registry: &UnitRegistry) -> Result<CborValue> {
    match item {
        DocumentValue::Null => Ok(CborValue::Null),
        DocumentValue::Bool(b) => Ok(CborValue::Bool(*b)),
        DocumentValue::Int(n) => Ok(CborValue::Int(n.clone())),
        DocumentValue::Decimal(d) => Ok(CborValue::from_decimal(d)),
        DocumentValue::Float(f) => Ok(CborValue::Float(*f)),
        DocumentValue::Bytes(b) => Ok(CborValue::Bytes(b.clone())),
        DocumentValue::Text(s) => Ok(CborValue::Text(s.clone())),
        DocumentValue::Measurement(m) => {
            let tag = m.to_tag();
            let verified = Measurement::from_tag_with_registry(&tag, registry)?;
            if &verified != m {
                return Err(Error::new(
                    ErrorCode::Unit,
                    "measurement belongs to a different unit registry",
                ));
            }
            Ok(tag)
        }
        DocumentValue::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for v in items {
                out.push(write_doc_value(v, registry)?);
            }
            Ok(CborValue::Array(out))
        }
        DocumentValue::Map(entries) => {
            let mut out = Vec::with_capacity(entries.len());
            for (k, v) in entries {
                let ck = match k {
                    DocumentKey::Text(s) => CborValue::Text(s.clone()),
                    DocumentKey::Int(n) => CborValue::Int(n.clone()),
                };
                out.push((ck, write_doc_value(v, registry)?));
            }
            Ok(CborValue::Map(out))
        }
        DocumentValue::Tag(num, inner) => Ok(CborValue::Tag(*num, inner.clone())),
    }
}
