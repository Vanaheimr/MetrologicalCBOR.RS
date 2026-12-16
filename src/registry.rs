//! Immutable unit registries. A private ID has meaning only within its registry.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
#[cfg(feature = "std")]
use std::sync::OnceLock;

use crate::errors::{Error, ErrorCode, Result};
use crate::units::{Unit, STANDARD_ALIASES};

/// A private unit definition with an identifier in `32768..=65535`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PrivateUnit {
    pub id: u16,
    pub symbol: String,
    pub aliases: Vec<String>,
}

/// Either a standard specification unit or a registered private unit.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum NamedUnit {
    Standard(Unit),
    Private(PrivateUnit),
}

impl NamedUnit {
    pub fn id(&self) -> u16 {
        match self {
            NamedUnit::Standard(u) => u.id(),
            NamedUnit::Private(p) => p.id,
        }
    }

    pub fn symbol(&self) -> &str {
        match self {
            NamedUnit::Standard(u) => u.symbol(),
            NamedUnit::Private(p) => &p.symbol,
        }
    }

    pub fn is_celsius(&self) -> bool {
        matches!(self, NamedUnit::Standard(Unit::Celsius))
    }

    pub fn is_affine(&self) -> bool {
        self.is_celsius()
    }
}

impl From<Unit> for NamedUnit {
    fn from(u: Unit) -> Self {
        NamedUnit::Standard(u)
    }
}

#[derive(Debug)]
struct RegistryInner {
    units: BTreeMap<u16, NamedUnit>,
    symbols: BTreeMap<String, u16>,
}

/// An immutable unit registry.
///
/// Cloning a `UnitRegistry` is cheap (`Arc`-backed). Calling [`register`](Self::register)
/// returns a new extended registry without mutating the original.
#[derive(Debug, Clone)]
pub struct UnitRegistry {
    inner: Arc<RegistryInner>,
}

#[cfg(feature = "std")]
static STANDARD_REGISTRY: OnceLock<UnitRegistry> = OnceLock::new();

impl Default for UnitRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl UnitRegistry {
    /// Return a reference to the shared standard registry containing the 50 specification units.
    #[cfg(feature = "std")]
    pub fn standard() -> &'static Self {
        STANDARD_REGISTRY.get_or_init(Self::build_standard)
    }

    /// Create a fresh registry with the 50 standard units (works in `no_std`).
    pub fn new() -> Self {
        #[cfg(feature = "std")]
        {
            Self::standard().clone()
        }
        #[cfg(not(feature = "std"))]
        {
            Self::build_standard()
        }
    }

    fn build_standard() -> Self {
        let mut units = BTreeMap::new();
        let mut symbols = BTreeMap::new();
        for &u in Unit::ALL {
            units.insert(u.id(), NamedUnit::Standard(u));
            symbols.insert(u.symbol().to_string(), u.id());
        }
        for &(alias, id) in STANDARD_ALIASES {
            symbols.insert(alias.to_string(), id);
        }
        Self {
            inner: Arc::new(RegistryInner { units, symbols }),
        }
    }

    pub fn len(&self) -> usize {
        self.inner.units.len()
    }

    pub fn is_empty(&self) -> bool {
        self.inner.units.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &NamedUnit> {
        self.inner.units.values()
    }

    pub fn by_id(&self, id: u64) -> Result<&NamedUnit> {
        let id_u16 =
            u16::try_from(id).map_err(|_| Error::new(ErrorCode::Unit, "unknown unit ID"))?;
        self.inner
            .units
            .get(&id_u16)
            .ok_or_else(|| Error::new(ErrorCode::Unit, "unknown unit ID"))
    }

    pub fn by_symbol(&self, symbol: &str) -> Result<&NamedUnit> {
        let id = self
            .inner
            .symbols
            .get(symbol)
            .ok_or_else(|| Error::new(ErrorCode::Unit, "unknown unit symbol"))?;
        self.inner
            .units
            .get(id)
            .ok_or_else(|| Error::new(ErrorCode::Unit, "unknown unit symbol"))
    }

    pub fn find_id(&self, symbol: &str) -> Option<u16> {
        self.inner.symbols.get(symbol).copied()
    }

    /// Register a private unit ID (`32768..=65535`) and return a new extended registry.
    pub fn register(&self, id: u16, symbol: &str, aliases: &[&str]) -> Result<Self> {
        if id < 32768 {
            return Err(Error::new(
                ErrorCode::Unit,
                "private unit IDs must be in 32768..65535",
            ));
        }
        if self.inner.units.contains_key(&id) {
            return Err(Error::new(ErrorCode::Unit, "unit ID already registered"));
        }
        let mut symbols = self.inner.symbols.clone();
        for &token in core::iter::once(&symbol).chain(aliases.iter()) {
            if !is_valid_unit_token(token) {
                return Err(Error::new(ErrorCode::Unit, "invalid unit spelling"));
            }
            if symbols.contains_key(token) {
                return Err(Error::new(
                    ErrorCode::Unit,
                    "unit symbol or alias already registered",
                ));
            }
            symbols.insert(token.to_string(), id);
        }
        let mut units = self.inner.units.clone();
        units.insert(
            id,
            NamedUnit::Private(PrivateUnit {
                id,
                symbol: symbol.to_string(),
                aliases: aliases.iter().map(|s| (*s).to_string()).collect(),
            }),
        );
        Ok(Self {
            inner: Arc::new(RegistryInner { units, symbols }),
        })
    }
}

fn is_valid_unit_token(token: &str) -> bool {
    if token.is_empty() {
        return false;
    }
    const FORBIDDEN: &str = ",*·^=±()×μΩ⁻⁰¹²³⁴⁵⁶⁷⁸⁹";
    for ch in token.chars() {
        if ch.is_control() || ch.is_whitespace() || FORBIDDEN.contains(ch) {
            return false;
        }
    }
    true
}
