//! Standalone micro-benchmark for MetrologicalCBOR.RS (zero external dependencies).
//!
//! Run with:
//!   cargo run --release --example benchmark -- --quick
//!   cargo run --release --example benchmark

use std::env;
use std::hint::black_box;
use std::time::Instant;

use metrological_cbor::{
    decode, from_json_with_options, to_json, DecodeLimits, Document, Measurement, ReadingMode,
    UnitRegistry,
};

fn bench<F: FnMut()>(name: &str, readings_per_call: usize, batches: usize, iters: usize, mut f: F) {
    // Warm-up
    f();

    let mut samples_ns = Vec::with_capacity(batches);
    for _ in 0..batches {
        let start = Instant::now();
        for _ in 0..iters {
            f();
        }
        let elapsed_ns = start.elapsed().as_nanos() as f64;
        samples_ns.push(elapsed_ns / (iters as f64));
    }
    samples_ns.sort_by(|a, b| a.total_cmp(b));
    let median_ns = samples_ns[samples_ns.len() / 2];
    let p95_ns = samples_ns[(samples_ns.len() * 95).div_ceil(100).saturating_sub(1)];
    let readings_per_sec = (readings_per_call as f64) * 1e9 / median_ns;

    println!(
        "| {:<28} | {:>10.3} µs | {:>10.3} µs | {:>14.0} |",
        name,
        median_ns / 1_000.0,
        p95_ns / 1_000.0,
        readings_per_sec
    );
}

fn make_json_array(count: usize) -> String {
    let mut out = String::with_capacity(count * 14 + 2);
    out.push('[');
    for i in 0..count {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!("\"{}.{:02} kWh\"", i, i % 100));
    }
    out.push(']');
    out
}

fn main() {
    let quick = env::args().any(|a| a == "--quick");
    let batches = if quick { 3 } else { 7 };
    let single_iters = if quick { 100 } else { 5_000 };
    let bignum_iters = if quick { 20 } else { 500 };
    let doc_iters = if quick { 3 } else { 15 };

    let reg = UnitRegistry::standard();
    let energy = Measurement::parse("1.10 kWh").unwrap();
    let energy_cbor = energy.to_cbor().unwrap();
    let unc = Measurement::parse("(230.00 ±0.12) V, k=2, p=0.95, dist=normal, ν=45").unwrap();
    let unc_cbor = unc.to_cbor().unwrap();
    let product = Measurement::parse("4.5 nV·Hz^-1/2").unwrap();
    let product_cbor = product.to_cbor().unwrap();
    let bignum_text = format!("1{} A", "0".repeat(999));
    let bignum = Measurement::parse(&bignum_text).unwrap();
    let bignum_cbor = bignum.to_cbor().unwrap();

    let json_1k = make_json_array(1_000);
    let cbor_1k =
        from_json_with_options(&json_1k, ReadingMode::Auto, &DecodeLimits::DEFAULT, reg).unwrap();
    let doc_1k = Document::from_cbor(&cbor_1k).unwrap();

    println!(
        "| {:<28} | {:>13} | {:>13} | {:>14} |",
        "Operation", "Median / call", "P95 / call", "Readings / s"
    );
    println!("|---|---:|---:|---:|");

    bench("energy/encode", 1, batches, single_iters, || {
        black_box(energy.to_cbor().unwrap());
    });
    bench("energy/decode", 1, batches, single_iters, || {
        black_box(Measurement::from_cbor(&energy_cbor).unwrap());
    });
    bench("energy/parse", 1, batches, single_iters, || {
        black_box(Measurement::parse("1.10 kWh").unwrap());
    });
    bench("energy/format", 1, batches, single_iters, || {
        black_box(energy.to_text());
    });
    bench("uncertainty/decode+format", 1, batches, single_iters, || {
        let m = Measurement::from_cbor(&unc_cbor).unwrap();
        black_box(m.to_text());
    });
    bench("product/decode+format", 1, batches, single_iters, || {
        let m = Measurement::from_cbor(&product_cbor).unwrap();
        black_box(m.to_text());
    });
    bench("bignum-1000d/decode+encode", 1, batches, bignum_iters, || {
        let m = Measurement::from_cbor(&bignum_cbor).unwrap();
        black_box(m.to_cbor().unwrap());
    });
    bench("json/encode/1000", 1_000, batches, doc_iters, || {
        black_box(
            from_json_with_options(&json_1k, ReadingMode::Auto, &DecodeLimits::DEFAULT, reg)
                .unwrap(),
        );
    });
    bench("json/decode/1000", 1_000, batches, doc_iters, || {
        let val = decode(&cbor_1k).unwrap();
        black_box(to_json(&val).unwrap());
    });
    bench("document/encode/1000", 1_000, batches, doc_iters, || {
        black_box(doc_1k.to_cbor().unwrap());
    });
    bench("document/decode/1000", 1_000, batches, doc_iters, || {
        black_box(Document::from_cbor(&cbor_1k).unwrap());
    });
}
