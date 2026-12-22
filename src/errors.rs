//! Stable failure categories shared by the wire, text, JSON and model APIs.

use alloc::string::String;
use core::fmt;

/// Stable error categories matching the Python and TypeScript implementations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorCode {
    Cbor,
    Truncated,
    Trailing,
    Utf8,
    DuplicateKey,
    NonDeterministic,
    Config,
    Depth,
    Items,
    String,
    Array,
    Map,
    Bignum,
    Input,
    Number,
    Mantissa,
    Exponent,
    Reading,
    Unit,
    Prefix,
    Uncertainty,
    Text,
    Json,
    JsonLimit,
}

impl ErrorCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Cbor => "invalid_cbor",
            Self::Truncated => "truncated",
            Self::Trailing => "trailing_bytes",
            Self::Utf8 => "invalid_utf8",
            Self::DuplicateKey => "duplicate_key",
            Self::NonDeterministic => "non_deterministic",
            Self::Config => "invalid_limits",
            Self::Depth => "depth_limit",
            Self::Items => "item_limit",
            Self::String => "string_limit",
            Self::Array => "array_limit",
            Self::Map => "map_limit",
            Self::Bignum => "bignum_limit",
            Self::Input => "input_limit",
            Self::Number => "invalid_number",
            Self::Mantissa => "mantissa_limit",
            Self::Exponent => "exponent_limit",
            Self::Reading => "invalid_reading",
            Self::Unit => "invalid_unit",
            Self::Prefix => "invalid_prefix",
            Self::Uncertainty => "invalid_uncertainty",
            Self::Text => "invalid_text",
            Self::Json => "invalid_json",
            Self::JsonLimit => "json_output_limit",
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A rejected input or invalid construction.
///
/// `offset` is a zero-based byte position for CBOR reader errors and `None` otherwise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub code: ErrorCode,
    pub message: String,
    pub offset: Option<usize>,
}

impl Error {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            offset: None,
        }
    }

    pub fn at(code: ErrorCode, message: impl Into<String>, offset: usize) -> Self {
        Self {
            code,
            message: message.into(),
            offset: Some(offset),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(offset) = self.offset {
            write!(f, "{} (at byte {})", self.message, offset)
        } else {
            f.write_str(&self.message)
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for Error {}

pub type Result<T> = core::result::Result<T, Error>;
