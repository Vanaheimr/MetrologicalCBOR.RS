# Working on MetrologicalCBOR.RS

This crate implements the measurement and JSON profiles of Metrological CBOR
(tag 44252) in Rust. The
[specification](https://github.com/OpenChargingTechnology/Whitepapers/tree/master/MetrologicalCBOR)
decides what is correct. Use English for code, comments, documentation and
commit messages.

## Find the right module

| Area | Modules in `src/` |
| --- | --- |
| CBOR reader and writer with limits | `cbor.rs` |
| Exact numbers | `bigint.rs`, `decimal.rs` |
| Values, units and uncertainty | `model.rs`, `units.rs`, `registry.rs` |
| Text form of a reading | `text.rs` |
| Documents and JSON | `document.rs` (typed tree), `json.rs` (exact text conversion) |
| Error codes | `errors.rs` |
| Adapter for the conformance suite | `bin/mcbor-conformance.rs`, `sha256.rs` |

`lib.rs` defines the public API. Signatures and certificates belong in
[COSE.RS](https://github.com/Vanaheimr/COSE.RS), which builds on the `master`
branch of this repository. A breaking change here breaks its next build.

## Rules to keep

- No third-party crates. The library must build without the feature `std`, so
  use `core` and `alloc` and put anything else behind that feature.
- Rust 1.75 must be able to build it. Do not use newer language features.
- Never change a reading. `5` and `5.0` are different values on the wire,
  absent uncertainty is not zero uncertainty, and nothing is rounded silently.
  Use `Decimal` and `BigInt`. An `f64` must not come between CBOR, text and JSON.
- `PartialEq` compares representations. Use `same_quantity` to compare quantities.
- Invalid input returns `Error` with an `ErrorCode`. No input may cause a panic,
  so avoid `unwrap`, unchecked indexing and overflowing arithmetic on parsed values.
- Keep every bound of `DecodeLimits` and test it at the boundary and one beyond
  it. Check a declared length before allocating memory for it.
- The conformance adapter records what the library does. It must not read the
  expected results in the vector files.

## Build and test

```sh
cargo check --all-targets
cargo check --no-default-features
cargo test
cargo clippy --all-targets
cargo doc --no-deps
```

- CI treats warnings of `cargo check` and `cargo doc` as errors. Set
  `RUSTFLAGS` and `RUSTDOCFLAGS` to `-D warnings` to get the same result.
- `cargo test --test annex -- --nocapture` runs the vectors of the
  specification. Set `MCBOR_VECTORS` to its `MetrologicalCBOR/test-vectors`
  folder first. Without it the test passes and only prints that it was skipped.
- `cargo package --no-verify` checks the contents of the crate.
- Run `cargo run --release --example benchmark -- --quick` if you change the codec.

## Prepare the change

- Add a test that fails without the change, with the expected bytes written out
  and not computed by the encoder under test.
- [MCBORConformanceTests](https://github.com/Vanaheimr/MCBORConformanceTests)
  compares this crate with the libraries in C#, TypeScript and Python. Run it
  for changes to encoding, text, JSON or limits.
- Update [docs/api.md](docs/api.md) and the examples in [README.md](README.md)
  if they are affected. The Rust examples in the README are compiled as doc tests.
- State which checks you ran and which you left out.
