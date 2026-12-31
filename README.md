# desheor-rs

Continuous-time patient microsimulation and discrete event simulation for health economics. The Rust library supports history-dependent treatment decisions, competing risks, finite-capacity services and paired probabilistic sensitivity analysis (PSA).

## Hospital capacity study

The [FY2024 CMS extract](data/MANIFEST.md) contains one report per selected hospital. Days per discharge divides the sum of inpatient days by total discharges.

<!-- observed -->
| Cohort | Reports | Beds | Discharges | Inpatient days | Days per discharge |
|---|---:|---:|---:|---:|---:|
| Full extract | 2,977 | 617,104 | 30,656,401 | 154,237,121 | 5.031156 |
| Wisconsin | 65 | 9,432 | 446,906 | 2,197,715 | 4.917622 |
<!-- /observed -->

Run the paired bed-capacity model on Wisconsin, then fit a descriptive model on the full extract.

```sh
cargo run --release --bin desheor -- capacity data/cms_hcris_fy2024_sth.csv WI 4 42 0.1 0.03
cargo run --release --bin desheor -- fit data/cms_hcris_fy2024_sth.csv crv1
```

`capacity FILE STATE|ALL DRAWS SEED LOS_HALF_WIDTH ANNUAL_FORCE` returns one row per draw and arm. The study uses four draws for reproducible timing. Each draw simulates 446,906 arrivals, one per reported Wisconsin discharge. An arrival takes the next available bed at its own hospital. Both arms share the same arrivals and service durations. The second arm adds one bed at every hospital.

<!-- capacity -->
| Simulated capacity | Mean wait (minutes) | Delayed (%) | Discounted cost proxy (USD) | Discounted bed-days |
|---|---:|---:|---:|---:|
| Reported beds | 20.4136 | 1.4376 | 15,864.8036 | 4.945518 |
| One extra per site | 11.4994 | 1.2109 | 15,864.8084 | 4.945520 |
<!-- /capacity -->

These are **simulated means per admission** across the four draws. The model starts empty and drains all queues. Interarrival and service times are independent exponentials with means of 365 / discharges and inpatient days / discharges, in days. One common multiplier per draw scales mean stays uniformly over [0.9, 1.1]. The 365-day exposure, uncertainty range and annual continuous discount force of 0.03 are scenario assumptions.

The daily cost proxy allocates total costs in proportion to inpatient charges, then divides by inpatient days. Earlier service increases the present value of an otherwise identical stay. The model excludes staffing, the cost of adding beds, patient outcomes and demand changes. These reports cannot identify actual waits or the cost-effectiveness of extra capacity. The four draws do not support uncertainty intervals.

### Input and calibration

Use headered CSV or a `.json` array of objects with the [manifest fields](data/MANIFEST.md). Only `provider_ccn` is optional. Missing fields in JSON, nulls, blanks, dots, NA, N/A and NaN strings cause complete-case exclusion, reported on stderr. Use JSON null for missing numbers. The loader rejects duplicate report IDs, infinities, nonpositive denominators and fractional bed or discharge counts.

`fit FILE METHOD` regresses log days per discharge on an intercept, log beds and log discharges. On the full extract the log-bed coefficient is **0.319775** (state-clustered CRV1 SE **0.023748**), conditional on discharge volume. Hospital case mix and reporting periods can differ. The coefficient describes association.

- `classical`, `hc0` through `hc3` and state-clustered `crv1` through `crv3` use the retained SVD space. CRV1 applies the group and residual degrees-of-freedom corrections. CRV2 uses the inverse square root of each residual-maker block. CRV3 uses its inverse with the (G − 1) / G factor.
- `hac:L` uses Bartlett weights through lag L in input order. Use it only with meaningfully ordered observations. `bootstrap:B` resamples B sets of report rows with replacement using seed 42. This pairs bootstrap assumes independent rows.
- Rank uses the largest singular value × max(rows, columns) × machine epsilon. The fit reports retained condition number, maximum leverage and residual SD. A deficient design yields a minimum-norm solution. Individual aliased effects are unidentified. Singular leverage corrections and bootstrap draws that lose rank return errors.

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

- For positive cause-specific hazards, `Key::race` selects the minimum of −ln(Uᵢ)/λᵢ. Zero disables a cause. `Key::piecewise_race` keeps one threshold per cause across successive intervals of given duration, censoring at the end of the last interval. For other survival laws, transform an open-interval uniform and schedule the resulting delay. Recompute conditional residual lifetimes explicitly when updating nonmemoryless clocks.
- Over duration Δ starting at t, a rate v earns v exp(−rt) [−expm1(−rΔ)]/r, with limit vΔ at r = 0. A point reward earns v exp(−rt). Costs and QALYs can use separate nonnegative forces.
- A four-way heap orders events by time, lower numeric priority, then insertion order. System priority is zero. The DES processes the horizon inclusively and accrues unfinished waiting and service through censoring. Each patient may hold or await one unit at a time. Queues are FIFO. The event budget includes invalidated entries.
- `psa` returns one array of arm means per parameter draw. SplitMix64 mixing derives keys by draw, stream, patient, line and cause. Keep addresses aligned across arms for common random numbers. `indexed_psa` also passes the patient index for empirical covariates. Fixed 1,024-patient blocks merge in index order. `paired_psa` can reuse patient-level work across arms. `population_psa` parallelizes independent draws while preserving within-population interactions.
- `net_benefit` computes incremental net monetary benefit for arm 1 relative to arm 0, its Monte Carlo standard error across independent draws, the fraction strictly positive and paired versus independent-arm variance estimates. Pairing can change variance in either direction.

## Measured performance

[Samples, hardware, versions, calibration errors and unrounded outputs](benchmarks/results.json) from the same Apple M5 Max host. Each median covers seven in-process runs after one warmup. The ratios divide each row’s time by the indicated Rust time. A value above one favors Rust.

<!-- timings -->
| Implementation | Workers | Median ms | Time / serial Rust | Time / parallel Rust | Max absolute error vs Rust |
|---|---:|---:|---:|---:|---:|
| Python NumPy + heapq | 1 | 718.649 | 21.104× | 146.048× | 2.082e-17 |
| Clang C | 1 | 35.676 | 1.048× | 7.250× | 0 |
| Rust Rayon | 1 | 34.052 | 1.000× | 6.920× | 0 |
| Clang C | 8 | 5.129 | 0.151× | 1.042× | 0 |
| Rust Rayon | 8 | 4.921 | 0.145× | 1.000× | 0 |
<!-- /timings -->

Each run evaluates 3,575,248 admission paths across two capacities and four draws. Timings include random draws, queueing, discounting and reduction. Parsing, startup, pool creation and serialization are outside the timers. The [C reference](benchmarks/reference.c) uses Clang `-O3 -mcpu=native -ffp-contract=off` and pthreads. Rust uses native CPU targeting, release optimization level 3, fat LTO and one codegen unit. Both process blocks of 128 pairs of uniforms and share service schedules until the first delay. The [Python reference](benchmarks/check.py) generates NumPy arrays and uses independent binary heaps for both arms. All engines reuse the same random variates.

The gate compares every unrounded draw, arm and metric against an absolute tolerance of 1e-10. Both native implementations must also reproduce their serial results exactly across worker counts. Rscript was unavailable on the measurement host. These are comparisons of implementations of the bed queue, with no timing claim for commercial products, general DES callbacks or treatment sequences.

## Local verification

Run `./scripts/verify.sh` with Rust 2024 edition support, rustfmt, Clippy, Clang, Python 3.11+, NumPy, SciPy and statsmodels. Set `PYTHON` to select an interpreter. Verification checks tracked files, builds and runs release tests and the capacity example, reruns the benchmarks and checks the saved tables. Use `./scripts/verify.sh --record` to replace the measurement record and regenerate all three tables. See the [codebase ledger](docs/CODEBASE_LEDGER.md).

MIT licensed.
