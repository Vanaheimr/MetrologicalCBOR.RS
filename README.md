# MetrologicalCBOR.RS

[![CI](https://github.com/Vanaheimr/MetrologicalCBOR.RS/actions/workflows/ci.yml/badge.svg?branch=master)](https://github.com/Vanaheimr/MetrologicalCBOR.RS/actions/workflows/ci.yml)
[![Nightly](https://github.com/Vanaheimr/MetrologicalCBOR.RS/actions/workflows/nightly.yml/badge.svg?branch=master)](https://github.com/Vanaheimr/MetrologicalCBOR.RS/actions/workflows/nightly.yml)
[![Rust 1.75+](https://img.shields.io/badge/Rust-1.75%2B-DEA584?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![License Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

Independent Rust implementation of Metrological CBOR (CBOR tag 44252) for the
measurement and JSON profiles of [MCBORConformanceTests](https://github.com/Vanaheimr/MCBORConformanceTests).
Uses zero external runtime dependencies and supports `no_std` + `alloc` targets
(disable the default `std` feature for embedded metering firmware).

The [Metrological CBOR specification](https://github.com/OpenChargingTechnology/Whitepapers/tree/master/MetrologicalCBOR)
defines the tag semantics, text grammar, document-level JSON conversion and shared test vectors.

[Quick start](#quick-start) · [API reference](docs/api.md) ·
[Implementation comparison](docs/compatibility.md) ·
[Benchmarks](#benchmarks) · [Continuous integration](#continuous-integration)

## Features

- Exact scale-preserving decimal numbers (`Decimal`) backed by arbitrary-precision integers (`BigInt`) up to 1,000 significant digits and 10,000 decimal places, including exact addition, subtraction, quantity comparison and rounded division.
- All 50 standard units, 11 standard symbol aliases, 25 SI prefixes, compound unit products with integer or reduced rational exponents, and all 5 GUM uncertainty fields and distributions (including `standard_uncertainty(scale, rounding)`).
- Exact physical quantity comparison (`compare_quantity` / `same_quantity`, spec §6) alongside strict representation equality (`PartialEq`).
- Immutable `UnitRegistry` supporting private unit IDs (`32768..=65535`) with duplicate and collision checks.
- Bounded deterministic CBOR encoder and decoder (RFC 8949) with `DecodeLimits`, zero-based byte error offsets and RFC 8949 §8 `diagnostic()` notation.
- Lossless canonical Unicode and ASCII (`to_ascii()`) metrological text formatting and tolerant parsing (`metrological-text.md` §2).
- Exact document-level CBOR ↔ JSON text conversion (`metrological-text.md` §3) with `ReadingPolicy::None`, `Auto`, RFC 6901 `Pointers`, custom `Predicate` and configurable `ToJsonOptions`.
- Typed mutable `Document` tree API for nested metering records.
- `no_std` + `alloc` compatible core library (`--no-default-features`).
- Built-in Protocol v1 conformance runner binary (`mcbor-conformance`).

## Quick start

```rust
use metrological_cbor::{Measurement, Prefix, RoundingMode, Unit};

let energy = Measurement::parse("1.10 kWh").unwrap();
assert_eq!(energy.prefix(), Prefix::Kilo);

let wire = energy.to_cbor().unwrap();
let decoded = Measurement::from_cbor(&wire).unwrap();
assert_eq!(decoded.to_text(), "1.10 kWh");
assert_eq!(decoded, energy);

// Exact quantity comparison across prefixes (representation differs, quantity matches)
let a = Measurement::parse("5.0 mA").unwrap();
let b = Measurement::parse("0.005 A").unwrap();
assert_ne!(a, b);
assert!(a.same_quantity(&b));

// Standard uncertainty u = U / k
let v = Measurement::parse("(230.00 ±0.12) V, k=2").unwrap();
assert_eq!(
    v.standard_uncertainty(3, RoundingMode::HalfEven).unwrap().unwrap().to_string(),
    "0.060"
);
assert_eq!(v.to_ascii(), "(230.00 +/-0.12) V, k=2");
```

### Schema-aware JSON conversion with RFC 6901 JSON Pointers

```rust
use metrological_cbor::{
    decode, from_json_with_policy, DecodeLimits, ReadingPolicy, UnitRegistry,
};

let json = r#"{"label":"5 A","energy":"1.10 kWh"}"#;
let cbor = from_json_with_policy(
    json,
    ReadingPolicy::Pointers(&["/energy"]),
    &DecodeLimits::DEFAULT,
    UnitRegistry::standard(),
)
.unwrap();
// "/label" stays a plain text string; "/energy" becomes CBOR tag 44252.
let _doc = decode(&cbor).unwrap();
```

### Private units

```rust
use metrological_cbor::{DecodeLimits, Measurement, UnitRegistry};

let units = UnitRegistry::standard()
    .register(40000, "pulse", &["pulses"])
    .unwrap();
let reading = Measurement::parse_with_registry("1.20 kpulses", &units).unwrap();
assert_eq!(reading.to_text(), "1.20 kpulse");

let wire = reading.to_cbor().unwrap();
assert!(Measurement::from_cbor(&wire).is_err());
assert_eq!(
    Measurement::from_cbor_with_options(&wire, &DecodeLimits::DEFAULT, true, &units).unwrap(),
    reading
);
```

### `no_std` usage

```toml
[dependencies]
metrological-cbor = { version = "0.1", default-features = false }
```

## Building and testing

```sh
cargo test
cargo check --no-default-features
cargo build --release
```

Run the Protocol v1 conformance runner or isolated private-unit probe:

```sh
cargo run --release --bin mcbor-conformance -- --protocol 1 results.json path/to/values.json
cargo run --release --bin mcbor-conformance -- --private-units
```

## Benchmarks

```sh
cargo run --release --example benchmark -- --quick
cargo run --release --example benchmark
```

## Continuous integration

CI runs on pushes to `master`, pull requests and manual dispatch across Linux (MSRV 1.75 and stable), Windows and macOS, including a `no_std` check (`--no-default-features`). The Linux stable job also checks the [pinned specification annex](https://github.com/OpenChargingTechnology/Whitepapers/tree/932880a27d37a1950fef5490889ef256f7bea908/MetrologicalCBOR/test-vectors). A separate job verifies warning-free compilation, `clippy`, `rustdoc` and crate packaging.

Nightly runs at 03:47 UTC and on manual dispatch across Linux (stable and beta), Windows and macOS against the latest specification annex on `master` and 5,000 generated round-trip readings seeded by `MCBOR_SEED`.

```sh
MCBOR_VECTORS=/path/to/Whitepapers/MetrologicalCBOR/test-vectors \
MCBOR_SEED=44252 \
MCBOR_GENERATED_CASES=5000 \
cargo test --release --test annex -- --nocapture
```

## License

[Apache License 2.0](LICENSE)
