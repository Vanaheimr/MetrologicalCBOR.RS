//! Metrological CBOR (tag 44252) in pure Rust.
//!
//! Zero external runtime dependencies, `no_std` + `alloc` compatible (disable default
//! `std` feature for embedded targets). Implements the tag 44252 specification,
//! lossless canonical and ASCII metrological text formatting, exact document-level
//! CBOR/JSON conversion with RFC 6901 JSON Pointer support, RFC 8949 diagnostic
//! notation, immutable private unit registries, and bounded deterministic CBOR encoding/decoding.

#![cfg_attr(not(feature = "std"), no_std)]

extern crate alloc;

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
pub use cbor::{decode, decode_with_options, diagnostic, encode, CborValue, DecodeLimits};
pub use decimal::{Decimal, RoundingMode, MAX_DIGITS, MAX_DOCUMENT_EXPONENT, MAX_EXPONENT};
pub use document::{Document, DocumentKey, DocumentValue};
pub use errors::{Error, ErrorCode, Result};
pub use json::{
    base64_encode, base64url_decode, base64url_encode, from_json, from_json_value,
    from_json_value_with_policy, from_json_with_options, from_json_with_policy, parse_json_pointer,
    to_json, to_json_pointer, to_json_with_options, to_json_with_registry, BytesEncoding,
    FloatMode, JsonPathSegment, MapKeyMode, ReadingMode, ReadingPolicy, ToJsonOptions,
    UnknownTagMode,
};
pub use model::{
    canonical, Measurement, Uncertainty, UnitExponent, UnitExpr, UnitFactor, METROLOGICAL_TAG,
};
pub use registry::{NamedUnit, PrivateUnit, UnitRegistry};
pub use text::{
    parse_tag, render_measurement, render_measurement_with_options, render_tag,
    render_tag_with_options, FormatOptions,
};
pub use units::{Distribution, Prefix, Unit};

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct _ReadmeDoctests;
