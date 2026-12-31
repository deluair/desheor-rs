# Codebase ledger

| Path under crates/ | Responsibility |
|---|---|
| desheor-core/src/lib.rs | Discount integrals, addressed uniforms, competing clocks, dynamic lifetimes and fixed paired strategies |
| desheor-core/src/calendar.rs | Contiguous 4-ary min-heap with stable sequence numbers, logarithmic push and pop |
| desheor-core/src/des.rs | Patient event callbacks, independent clinical and service generations, indexed doubly linked queues with constant-time removal, censoring and resource statistics |
| desheor-core/src/psa.rs | Rayon draw and patient parallelism, common random numbers, ordered block reduction |
| desheor-core/examples/capacity.rs | Paired capacity study with repeat visits and mortality competing with service |
| desheor-cli/src/main.rs | Treatment-sequence parser and CSV means |
| desheor-cli/src/bin/kernel.rs | In-process release benchmark and checksum reduction |

## Local receipts

`scripts/verify.sh` exited 0. Release tests passed for one heap unit test and eleven integration tests in [models.rs](../crates/desheor-core/tests/models.rs).

- 10,000 tied calendar items matched a sorted oracle. Clinical clock resets invalidated earlier appointments independently of service.
- FIFO tests covered two servers, zero-duration service, horizon truncation, withdrawal from the middle of a queue, interrupted service, transfer and stale completions. Invalid resource IDs, overlapping requests and unbounded immediate rescheduling returned errors.
- Discounted flows matched analytic integrals. A 100,000-sample exponential race checked mean time and cause share. History-dependent switching matched a hand calculation.
- Fixed paired strategies agreed with dynamic paths over 2,048 seeds at two discount forces. A 1,024-patient event model matched dynamic lifetimes without contention. Identical arms and one versus four Rayon workers gave identical PSA rows.
- The CLI and capacity example ran successfully. [Same-host measurements](../benchmarks/results.json) record nine samples per implementation. Python, C and both Rust configurations agreed on the integer vector `[78675974697, 38920761875, 89385723248, 41785537009]` in cost/QALY order by arm.

These checks establish implementation consistency for the tested scenarios. Clinical calibration and external model validation remain study-specific.
