# MetrologicalCBOR.RS

[![CI](https://github.com/Vanaheimr/MetrologicalCBOR.RS/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Vanaheimr/MetrologicalCBOR.RS/actions/workflows/ci.yml)
[![Nightly](https://github.com/Vanaheimr/MetrologicalCBOR.RS/actions/workflows/nightly.yml/badge.svg?branch=main)](https://github.com/Vanaheimr/MetrologicalCBOR.RS/actions/workflows/nightly.yml)
[![Rust 1.75+](https://img.shields.io/badge/Rust-1.75%2B-DEA584?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![License Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

Independent Rust implementation of Metrological CBOR (CBOR tag 44252) for the
measurement and JSON profiles of [MCBORConformanceTests](https://github.com/Vanaheimr/MCBORConformanceTests).
Uses only the Rust standard library with zero external runtime dependencies.

The [Metrological CBOR specification](https://github.com/OpenChargingTechnology/Whitepapers/tree/master/MetrologicalCBOR)
defines the tag semantics, text grammar, document-level JSON conversion and shared test vectors.

## Features

- Exact scale-preserving decimal numbers (`Decimal`) backed by arbitrary-precision integers (`BigInt`) up to 1,000 significant digits and 10,000 decimal places.
- All 50 standard units, 11 standard symbol aliases, 25 SI prefixes, compound unit products with integer or reduced rational exponents, and all 5 GUM uncertainty fields and distributions.
- Immutable `UnitRegistry` supporting private unit IDs (`32768..=65535`) with duplicate and collision checks.
- Bounded deterministic CBOR encoder and decoder (RFC 8949) with `DecodeLimits` and zero-based byte error offsets.
- Lossless metrological text parser and canonical formatter (`metrological-text.md` §2).
- Exact document-level CBOR ↔ JSON text conversion (`metrological-text.md` §3) without passing JSON numbers through binary floating point.
- Typed mutable `Document` tree API for nested metering records.
- Built-in Protocol v1 conformance runner binary (`mcbor-conformance`).

## Quick start

```rust
use metrological_cbor::{Measurement, Prefix, Unit};

let energy = Measurement::parse("1.10 kWh").unwrap();
assert_eq!(energy.prefix(), Prefix::Kilo);

let wire = energy.to_cbor().unwrap();
let decoded = Measurement::from_cbor(&wire).unwrap();
assert_eq!(decoded.to_text(), "1.10 kWh");
assert_eq!(decoded, energy);
```

### Uncertainty and scale preservation

```rust
use metrological_cbor::{Decimal, Distribution, Measurement, Prefix, Uncertainty, Unit};

let voltage = Measurement::new(
    Decimal::parse("230.00").unwrap(),
    Unit::Volt,
    Prefix::None,
    Some(
        Uncertainty::new(
            Decimal::parse("0.12").unwrap(),
            Some(Decimal::from_int(2).unwrap()),
            Some(Decimal::parse("0.95").unwrap()),
            Some(Distribution::Normal),
            Some(Decimal::from_int(45).unwrap()),
        )
        .unwrap(),
    ),
)
.unwrap();

assert_eq!(
    voltage.to_text(),
    "(230.00 ±0.12) V, k=2, p=0.95, dist=normal, ν=45"
);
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

## Building and testing

```sh
cargo test
cargo build --release
```

Run the Protocol v1 conformance runner:

```sh
cargo run --release --bin mcbor-conformance -- --protocol 1 results.json path/to/values.json
```

Run the isolated private-unit probe:

```sh
cargo run --release --bin mcbor-conformance -- --private-units
```

## Continuous integration

CI runs on pushes to `main`, pull requests and manual dispatch across Linux (MSRV 1.75 and stable), Windows and macOS. The Linux stable job also checks the [pinned specification annex](https://github.com/OpenChargingTechnology/Whitepapers/tree/932880a27d37a1950fef5490889ef256f7bea908/MetrologicalCBOR/test-vectors). A separate job verifies warning-free compilation, `clippy`, `rustdoc` and crate packaging.

Nightly runs at 03:47 UTC and on manual dispatch across Linux (stable and beta), Windows and macOS against the latest specification annex on `master` and 5,000 generated round-trip readings seeded by `MCBOR_SEED`.

```sh
MCBOR_VECTORS=/path/to/Whitepapers/MetrologicalCBOR/test-vectors \
MCBOR_SEED=44252 \
MCBOR_GENERATED_CASES=5000 \
cargo test --release --test annex -- --nocapture
```

## License

[Apache License 2.0](LICENSE)
