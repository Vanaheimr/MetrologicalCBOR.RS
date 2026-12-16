//! Metrological CBOR (tag 44252) in pure Rust.
//!
//! Zero external runtime dependencies. Implements the tag 44252 specification,
//! the lossless metrological text format, exact document-level CBOR/JSON conversion,
//! immutable private unit registries, and bounded deterministic CBOR encoding/decoding.

pub mod bigint;
pub mod cbor;
pub mod decimal;
pub mod document;
pub mod errors;
pub mod json;
pub mod model;
pub mod registry;
pub mod sha256;
pub mod text;
pub mod units;

pub use bigint::BigInt;
pub use cbor::{decode, decode_with_options, encode, CborValue, DecodeLimits};
pub use decimal::{Decimal, MAX_DIGITS, MAX_DOCUMENT_EXPONENT, MAX_EXPONENT};
pub use document::{Document, DocumentKey, DocumentValue};
pub use errors::{Error, ErrorCode, Result};
pub use json::{from_json, from_json_value, from_json_with_options, to_json, to_json_with_registry, ReadingMode};
pub use model::{canonical, Measurement, Uncertainty, UnitExponent, UnitExpr, UnitFactor, METROLOGICAL_TAG};
pub use registry::{NamedUnit, PrivateUnit, UnitRegistry};
pub use text::{parse_tag, render_measurement, render_tag};
pub use units::{Distribution, Prefix, Unit};
