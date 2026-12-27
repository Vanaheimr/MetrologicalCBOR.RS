# Implementation comparison

`MetrologicalCBOR.RS` implements the full measurement and JSON profiles of the
[Metrological CBOR specification](https://github.com/OpenChargingTechnology/Whitepapers/tree/master/MetrologicalCBOR)
and [metrological-text.md](https://github.com/OpenChargingTechnology/Whitepapers/blob/master/MetrologicalCBOR/metrological-text.md),
and is continuously cross-checked against `MetrologicalCBOR.NET` (C#), `MetrologicalCBOR.TS` and
`MetrologicalCBOR.PY` in [MCBORConformanceTests](https://github.com/Vanaheimr/MCBORConformanceTests).

| Area | Rust (`MetrologicalCBOR.RS`) | TypeScript (`MetrologicalCBOR.TS`) | Python (`MetrologicalCBOR.PY`) | C# (`MetrologicalCBOR.NET`) |
|---|---|---|---|---|
| Dependencies | Zero (`no_std` + `alloc` capable) | Zero | Stdlib only | .NET + Newtonsoft.Json |
| §3.1 Values | `BigInt`-backed `Decimal`, up to 1,000 digits and 10,000 decimal places | `bigint`-backed `DecimalNumber`, same bounds | `Decimal`, same bounds | `System.Decimal` |
| §3.2 & §4 Units | All 50 units, 11 aliases, products, rational powers, `UnitRegistry` (`32768..=65535`) | Same | Same | `UnitOfMeasure` / `UnitExpression` |
| §3.3 Prefixes | All 25 SI prefixes, `to_prefix` (rejects `°C`), `compare_quantity` / `same_quantity` | Same | `to_prefix` (rejects `°C`) | `SIPrefix`, `ConvertTo`, `EquivalentTo` |
| §3.4 Uncertainty | Bare & map forms, all 5 fields & distributions, `standard_uncertainty(scale, rounding)` | Same | Bare & map forms, all 5 fields & distributions | `MeasurementUncertainty` |
| Text §2 | Canonical Unicode + ASCII (`to_ascii()`), tolerant parser | Canonical Unicode + ASCII (`formatAscii`), tolerant parser | Canonical Unicode, tolerant parser | Canonical Unicode, tolerant parser |
| JSON §3 | Exact text parser/writer, `None`, `Auto`, RFC 6901 `Pointers`, `Predicate`, `ToJsonOptions`, `diagnostic` | Exact text parser/writer, `none`, `auto`, predicate, `ToJsonOptions`, `diagnostic` | Exact text via stdlib hooks, `auto=True/False` | `CBORJSON` |
| Resource bounds | All 7 `DecodeLimits` bounds with zero-based byte offsets | 6 `DecodeLimits` bounds | All 7 `DecodeLimits` bounds with byte offsets | `CBORReaderOptions` |
| COSE / X.509 | Separate `COSE.RS` crate | Separate `COSE.TS` package | Separate `COSE.PY` package | Separate `COSE.NET` library |
