# Codebase ledger

| Path under crates/ | Responsibility |
|---|---|
| desheor-core/src/lib.rs | Discount integrals, addressed uniforms, competing clocks, dynamic lifetimes and fixed paired strategies |
| desheor-core/src/calendar.rs | Contiguous 4-ary min-heap with stable sequence numbers, logarithmic push and pop |
| desheor-core/src/des.rs | Patient event callbacks, independent clinical and service generations, indexed doubly linked queues with constant-time removal, censoring and resource statistics |
| desheor-core/src/psa.rs | Rayon draw and patient parallelism, common random numbers, ordered block reduction |
| desheor-core/examples/capacity.rs | Paired capacity study with repeat visits and mortality competing with service |
| desheor-core/src/hospital.rs | Complete-case CSV/JSON input, ordered FIFO bed queues and hospital-by-draw capacity PSA |
| desheor-core/src/inference.rs | Thin-SVD least squares, variance estimators and log length-of-stay specification |
| desheor-cli/src/main.rs | Treatment sequences, capacity study, calibration and CSV output |
| desheor-cli/src/bin/kernel.rs | In-process release benchmark and checksum reduction |

## Existing model checks

`scripts/verify.sh` exited 0. Release tests passed for one heap unit test and eleven integration tests in [models.rs](../crates/desheor-core/tests/models.rs).

- 10,000 tied calendar items matched a sorted oracle. Clinical clock resets invalidated earlier appointments independently of service.
- FIFO tests covered two servers, zero-duration service, horizon truncation, withdrawal from the middle of a queue, interrupted service, transfer and stale completions. Invalid resource IDs, overlapping requests and unbounded immediate rescheduling returned errors.
- Discounted flows matched analytic integrals. A 100,000-sample exponential race checked mean time and cause share. History-dependent switching matched a hand calculation.
- Fixed paired strategies agreed with dynamic paths over 2,048 seeds at two discount forces. A 1,024-patient event model matched dynamic lifetimes without contention. Identical arms and one versus four Rayon workers gave identical PSA rows.

## 2026-12-31, empirical upgrade

**VERIFIED** against the [CMS 2024 distribution](https://data.cms.gov/sites/default/files/2026-10/46b1f5a0-a9dd-4431-beee-2ee7194b4135/CostReport_2024_Final.csv). All 2,977 staged report numbers and retained common fields matched. [Manifest](../data/MANIFEST.md) records file digests and projection. The selected hospitals reported 30,656,401 discharges. A separate one-draw run with `capacity ... ALL 1 42 0.1 0.03` processed that volume in both arms.

- Native ingestion keeps provider identifiers as text in the CSV and keys simulations by unique report number. Both CSV and JSON produced the same rank-two HC3 fit on the 56 reports with 49 beds, excluding three records with missing fields in a local check. NumPy least squares confirmed the rank and coefficients.
- The general calendar merges implicit time-zero entries with urgent events. Service starts count dispatched callbacks. A same-time cancellation before Start counts as withdrawal. Usage includes interrupted service, total queue time and numbers waiting and busy at censoring. A local priority check verified cancellation before Start. A subnormal discount force now recovers the zero-force limit. Unrepresentably late clocks are censored.
- Piecewise competing risks retain thresholds by cause. A local comparison over 10,000 keys matched a delayed constant-hazard race. The paired net-benefit mean and Monte Carlo standard error matched direct reduction of 32 capacity-example draws. The independent variance comparator sums marginal variances and includes outer-draw variation.
- Capacity PSA uses days internally, converts the annual force by dividing by 365 and drains each site. The ordered-arrival specialization probes for an idle bed, then heapifies under contention. The second heap diverges only at the first delay. The general DES remains necessary for cancellations and clinical callbacks. Parallel work starts with large hospitals, then reduces in input order.
- [Local verification](../scripts/verify.sh) runs the release suite, the capacity example, C and Python comparisons and ten calibration checks. Statsmodels supplies classical, HC0–HC3, CRV1 and HAC references. NumPy checks CRV2 and CRV3 in observation space and a paired-row bootstrap by repeated least squares. [Results](../benchmarks/results.json) retain all seven samples, numerical errors, toolchains and hardware. The earlier synthetic rounded-checksum benchmark is retired.

**COULD NOT CONFIRM** the upstream cohort selection beyond matching report IDs. This is a capacity scenario. The extract contains no patient-level arrival times, treatment effects or utility measurements. Rscript was absent from PATH. No commercial simulator was timed.
