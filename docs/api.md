# Rust API reference

Import public types and functions from `metrological_cbor`. The crate has zero
external runtime dependencies and supports `no_std` + `alloc` when compiled with
`default-features = false`.

## Measurement

`Measurement` is an immutable tag 44252 reading carrying a scale-preserving
`Decimal`, a `UnitExpr`, an SI `Prefix`, an optional `Uncertainty` and a
`UnitRegistry` reference.

- `Measurement::new(value, unit, prefix, uncertainty)` / `with_registry(...)`
- `Measurement::parse(text)` / `parse_with_registry(text, registry)`
- `Measurement::from_cbor(bytes)` / `from_cbor_with_options(bytes, limits, deterministic, registry)`
- `Measurement::from_json(text)` / `from_json_with_options(text, limits, registry)`
- `Measurement::from_tag(item)` / `from_tag_with_registry(item, registry)`
- `to_text()` / `Display` — canonical Unicode metrological text (`±`, `·`, `×10^`, `ν=`)
- `to_ascii()` — ASCII-operator rendering (`+/-`, `*`, `x10^`, `nu=`)
- `to_cbor()`, `to_tag()`, `to_json()`
- `to_prefix(prefix)` — exact rescaling of value and uncertainty magnitude; rejects affine `°C`
- `is_affine()`, `is_prefixed_affine()`, `total_exponent()`
- `compare_quantity(&other)` / `same_quantity(&other)` — exact Spec §6 quantity comparison over mantissa and total exponent (`5.0 mA` equals `0.005 A`)
- `standard_uncertainty(scale, rounding)` — computes `u = magnitude / k` using explicit `RoundingMode` (`HalfEven`, `HalfUp`, `Truncate`)

`PartialEq` compares representation (including scale, prefix, unit factor order and
uncertainty statements). Use `same_quantity` / `compare_quantity` for physical equality.

## Numbers (`BigInt` & `Decimal`)

- `BigInt`: arbitrary-precision signed integer supporting exact arithmetic (`+`, `-`, `*`, `div_rem`, `mul_pow10`, `cmp_abs_pow10`) and CBOR bignum conversions.
- `Decimal`: exact decimal preserving negative exponents up to `MAX_DIGITS = 1000` and `MAX_EXPONENT = 10_000`.
  - `Decimal::from_int`, `Decimal::from_parts`, `Decimal::parse`
  - `compare_quantity(&other)`, `checked_add(&other)`, `checked_sub(&other)`, `divide(&divisor, scale, rounding)`
  - `is_zero`, `is_one`, `is_positive`, `is_negative`, `is_valid_probability`, `rescale`

## Units, prefixes and `UnitRegistry`

- `Unit`: all 50 standard units (IDs 1..141) with `id()`, `symbol()`, `from_id()`, `is_affine()`.
- `Prefix`: all 25 SI prefix exponents (`-30..=30`) with `exponent()`, `symbol()`, `from_exponent()`.
- `UnitExponent`: `Int(i64)` (non-zero) or `Rational(i64, u64)` (reduced, denominator > 1).
- `UnitFactor` & `UnitExpr`: `Named(NamedUnit)` or `Product(Vec<UnitFactor>)`, with `is_affine()` and order-insensitive `same_unit_quantity(&other)`.
- `UnitRegistry`: `Arc`-backed immutable registry.
  - `UnitRegistry::standard()` (`std` feature) and `UnitRegistry::new()` (`std` and `no_std`)
  - `by_id(u64)`, `by_symbol(&str)`, `find_id(&str)`, `len()`, `iter()`
  - `register(id, symbol, aliases)` returns a new registry with a private unit (`32768..=65535`).

## Uncertainty

- `Uncertainty::standard(magnitude)` / `Uncertainty::new(magnitude, k, p, dist, dof)`
- Builder methods: `with_coverage_factor`, `with_coverage_probability`, `with_distribution`, `with_degrees_of_freedom`
- Inspection: `magnitude()`, `coverage_factor()`, `effective_coverage_factor()`, `coverage_probability()`, `distribution()`, `degrees_of_freedom()`, `is_map_form()`, `standard_uncertainty(scale, rounding)`
- `Distribution`: `Normal`, `Rectangular`, `Triangular`, `UShaped`, `StudentT`

## CBOR, diagnostic notation and limits

- `CborValue`: wire data model (`Int`, `Bytes`, `Text`, `Array`, `Map`, `Tag`, `Bool`, `Null`, `Undefined`, `Simple`, `Float`).
- `encode(&CborValue)` — RFC 8949 Core Deterministic Encoding (shortest heads, preferred bignums/floats, bytewise-sorted map keys).
- `decode(&[u8])` / `decode_with_options(&[u8], &DecodeLimits, deterministic)`
- `diagnostic(&CborValue)` — RFC 8949 Section 8 diagnostic notation (e.g. `44252([4([-1, 50]), 4, -3])`).
- `DecodeLimits`: `max_depth` (64), `max_items` (1,000,000), `max_string_bytes` (16 MiB), `max_array_items` (1,000,000), `max_map_pairs` (1,000,000), `max_bignum_bytes` (416), `max_input_bytes` (`None`).

## JSON conversion and RFC 6901 JSON Pointer

- `to_json(&CborValue)` / `to_json_with_registry(...)` / `to_json_with_options(&CborValue, &ToJsonOptions, &UnitRegistry)`
  - `ToJsonOptions`: `bytes` (`Base64Url`, `Base64`, `Hex`, `Error`), `map_keys` (`Error`, `Stringify`), `floats` (`Number`, `Error`), `unknown_tags` (`Error`, `Diagnostic`), `text` (`FormatOptions`), `max_depth`.
- `from_json(&str)` (defaults to `ReadingMode::None` per `metrological-text.md` §3.2)
- `from_json_with_options(text, ReadingMode, limits, registry)`
- `from_json_with_policy(text, ReadingPolicy, limits, registry)`:
  - `ReadingPolicy::None` — examine no strings
  - `ReadingPolicy::Auto` — try every non-key string; non-matching strings stay text
  - `ReadingPolicy::Pointers(&["/energy", "/readings/0"])` — RFC 6901 pointers; matching strings must be valid readings
  - `ReadingPolicy::Predicate(&|text, ptr| ...)` — custom per-path policy; matching strings must be valid readings
- `to_json_pointer(&[JsonPathSegment])`, `parse_json_pointer(&str)`
- `base64url_encode`, `base64url_decode`, `base64_encode`

## Document

`Document` wraps a mutable `DocumentValue` tree with typed `Measurement` and `Decimal` leaves:
- `Document::from_json`, `from_json_with_options`, `from_json_with_policy`
- `Document::from_cbor`, `from_cbor_with_options`
- `doc.to_cbor()`, `doc.to_json()`, `doc.to_json_with_options(&ToJsonOptions)`

## Errors

`Error { code: ErrorCode, message: String, offset: Option<usize> }`.
`ErrorCode` exposes 23 stable categories matching the Python and TypeScript implementations (`Cbor`, `Truncated`, `Trailing`, `Utf8`, `DuplicateKey`, `NonDeterministic`, `Config`, `Depth`, `Items`, `String`, `Array`, `Map`, `Bignum`, `Input`, `Number`, `Mantissa`, `Exponent`, `Reading`, `Unit`, `Prefix`, `Uncertainty`, `Text`, `Json`).
