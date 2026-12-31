# desheor-rs

Continuous-time patient microsimulation and discrete event simulation for health economics. The Rust library supports history-dependent treatment decisions, competing risks, finite-capacity services and paired probabilistic sensitivity analysis (PSA). Rayon is the only direct runtime dependency.

## Run a treatment sequence

```sh
cargo run --release --bin desheor -- 100000 42 10 0.03 \
  0.6,0.12,12000,0.85,500 0,0.27,15000,0.73,0
```

Supply patient count, seed, horizon in years and continuous discount force. Each subsequent argument specifies annual progression hazard, annual death hazard, annual cost, utility and one-time entry cost. Progression advances one line. Progression beyond the sequence ends observation. Use zero progression on a terminal line. Output is CSV with mean present cost and QALYs. The example inputs illustrate syntax and carry no clinical interpretation.

## Library

```sh
cargo add desheor-core --git https://github.com/deluair/desheor-rs
```

This model chooses the next treatment cost from elapsed time on the first line. The two strategies share the parameter draw and patient clocks.

```rust
use desheor_core::{Discount, Error, Line, Value, lifetime, psa};

fn study() -> Result<Vec<[Value; 2]>, Error> {
    let discount = Discount::new(1.03_f64.ln(), 1.015_f64.ln())?;
    psa(42, 100, 10_000, |k| 0.1 + 0.04 * k.uniform(0), |&death, key, arm| {
        lifetime(|line, time| match line {
            0 => Some(Line {
                progression: [0.6, 0.45][arm], death,
                rates: Value::new(12_000.0 + 1500.0 * arm as f64, 0.85),
                entry: Value::default(),
            }),
            1 => Some(Line {
                progression: 0.0, death: 2.0 * death,
                rates: Value::new(if time < 1.0 { 18_000.0 } else { 14_000.0 }, 0.7),
                entry: Value::new(500.0, 0.0),
            }),
            _ => None,
        }, key, 10.0, discount, 2)
    })
}
```

For shared resources, run `cargo run --release --example capacity`. The [infusion example](crates/desheor-core/examples/capacity.rs) compares two and three chairs under the same arrival and mortality draws. The callback receives a mutable tracker of any Rust type. Use `schedule` for clinical events, `reset_clocks` when hazards change, and `request` to join a resource queue. A grant produces `Start`, and automatic release precedes `Finish`. Termination removes queued requests or frees occupied capacity immediately.

## Numerical and scheduling contracts

- For positive cause-specific hazards, `Key::race` selects the minimum of −ln(Uᵢ)/λᵢ. Zero disables a cause. For other survival laws, transform an open-interval uniform and schedule the resulting delay. Recompute conditional residual lifetimes explicitly when updating nonmemoryless clocks.
- Over duration Δ starting at t, a rate v earns v exp(−rt) [−expm1(−rΔ)]/r, with limit vΔ at r = 0. A point reward earns v exp(−rt). Costs and QALYs can use separate nonnegative forces.
- A four-way heap orders events by time, lower numeric priority, then insertion order. System priority is zero. The DES processes the horizon inclusively and accrues unfinished waiting and service through censoring. Each patient may hold or await one unit at a time. Queues are FIFO. The event budget includes invalidated entries.
- `psa` returns one array of arm means per parameter draw. SplitMix64 mixing derives keys by draw, stream, patient, line and cause. Keep addresses aligned across arms for common random numbers. Fixed 1,024-patient blocks merge in index order. `paired_psa` can reuse patient-level work across arms. `population_psa` parallelizes independent draws while preserving within-population interactions.

## Measured performance

[Raw samples, checksums and toolchain](benchmarks/results.json) on Apple M4, macOS arm64, rustc 1.101.0, Apple Clang 21.0.0, NumPy 1.26.4 and SciPy 1.11.1. Each median covers nine in-process runs after one warmup. The workload is 16 mortality draws × 32,768 patients × two arms, or 1,048,576 patient paths with up to three lines over ten years.

| Implementation | Median ms | Time divided by 8-thread Rust time |
|---|---:|---:|
| NumPy / SciPy | 63.247 | 8.91× |
| Clang -O3, one thread | 53.113 | 7.48× |
| Rust, one Rayon worker | 38.566 | 5.43× |
| Rust, eight Rayon workers | 7.102 | 1.00× |

Rust evaluates fixed sequences in lockstep with `Strategies`, reusing exponential variates across arms. The [C](benchmarks/reference.c) and [vectorized Python](benchmarks/check.py) references regenerate identical variates per arm. The single-worker ratio against C was 1.38×. Timings include random draws, discounting and aggregation. They exclude compilation, process startup and output. These results apply to independent patients. Shared-resource DES throughput depends on event density and queue behavior.

Checksums sum draw means by arm, then round costs × 10⁵ and QALYs × 10⁹ to integers. Every run must match all four integers exactly. This allows small differences between floating-point math libraries.

## Verification and scope

Run `scripts/verify.sh` with Rust 2024 edition support, rustfmt, Clippy, Clang, Python 3, NumPy and SciPy. It checks for hosted workflow files, formats in check mode, lints, tests, builds and regenerates the benchmark record locally. See the [codebase ledger](docs/CODEBASE_LEDGER.md).

The independent patient kernels allocate no memory per lifetime. The DES reserves storage for the initial population and grows its calendar when necessary. Invalidated items remain until popped. Models supply their own parameters, distributions, policy logic and validation. The CLI handles fixed sequences only. The library does not estimate hazards from clinical data or establish clinical validity.

MIT licensed.
