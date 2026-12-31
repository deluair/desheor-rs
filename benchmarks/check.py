"""Independent FIFO and calibration oracles, plus in-process timings."""

import csv
import hashlib
import heapq
import io
import json
import os
import platform
import shutil
import statistics
import subprocess
import sys
import time
from datetime import UTC, datetime
from pathlib import Path

import numpy as np
import scipy
import statsmodels
import statsmodels.api as sm

ROOT = Path(__file__).resolve().parents[1]
BIN = ROOT / "target/release"
DATA = ROOT / "data/cms_hcris_fy2024_sth.csv"
RECORD = ROOT / "benchmarks/results.json"
SHA = "26548af923cd5987f190408d0a539515859d7cd019641098fd42b21a74319240"
RUNS, DRAWS, LIMIT = 7, 4, 1e-10


def mix(x):
    x = (x ^ (x >> 30)) * 0xBF58476D1CE4E5B9
    x = (x ^ (x >> 27)) * 0x94D049BB133111EB
    return x ^ (x >> 31)


def child(k, i):
    return mix(
        k + np.asarray(i, dtype=np.uint64) * 0x9E3779B97F4A7C15 + 0xD1B54A32D192ED03
    )


def uniform(k, i):
    return ((child(k, i) >> 12) + 0.5) / 4503599627370496.0


def queue(times, stays, capacity):
    free = [0.0] * capacity
    starts = np.empty(len(times))
    for i, (at, stay) in enumerate(zip(times, stays)):
        start = max(at, free[0])
        heapq.heapreplace(free, start + stay)
        starts[i] = start
    return starts


def run(rows):
    force = 0.03 / 365.0
    totals = np.zeros((DRAWS, 2, 4))
    for d in range(DRAWS):
        root = child(mix(np.array([42], dtype=np.uint64)), d)
        scale = 1.0 + 0.1 * (2.0 * uniform(child(root, 0), 0) - 1.0)
        for report, beds, n, days, price in rows:
            key = child(child(root, 1), report)
            k = child(key, np.arange(n, dtype=np.uint64))
            times = np.cumsum((-365.0 / n) * np.log(uniform(k, 0)))
            stays = -(scale * days / n) * np.log(uniform(k, 1))
            span = -np.expm1(-force * stays) / force
            for arm in range(2):
                starts = queue(times, stays, beds + arm)
                bed = np.cumsum(span * np.exp(-force * starts))[-1]
                totals[d, arm] += [
                    (starts - times).sum(),
                    np.count_nonzero(starts > times),
                    bed * price,
                    bed,
                ]
    return (totals / sum(row[2] for row in rows)).ravel()


def output(*args, stdin=None, **env):
    return subprocess.check_output(
        args, input=stdin, text=True, env={**os.environ, **env}
    ).strip()


def load():
    if hashlib.sha256(DATA.read_bytes()).hexdigest() != SHA:
        raise ValueError("CMS digest mismatch")
    with DATA.open() as f:
        full = list(csv.DictReader(f))
    wi = [r for r in full if r["state"] == "WI"]
    rows, lines = [], [str(len(wi))]
    for row in wi:
        values = [
            int(row[k])
            for k in (
                "rpt_rec_num",
                "beds",
                "discharges",
                "ip_days",
                "total_costs",
                "inpatient_charges",
                "outpatient_charges",
            )
        ]
        lines.append(" ".join(map(str, values)))
        report, beds, n, days, cost, ip, op = values
        rows.append((report, beds, n, days, cost / days * (ip / (ip + op))))
    return full, rows, "\n".join(lines) + "\n"


def difference(actual, expected):
    a, b = np.asarray(actual), np.asarray(expected)
    if a.shape != b.shape or not (np.isfinite(a).all() and np.isfinite(b).all()):
        raise ValueError("invalid output vector")
    error = float(np.max(np.abs(a - b)))
    if error > LIMIT:
        raise ValueError(f"absolute error {error} exceeds {LIMIT}")
    return error


def calibration(records):
    beds, discharges, days = (
        np.array([int(r[k]) for r in records])
        for k in ("beds", "discharges", "ip_days")
    )
    x = np.column_stack((np.ones(len(beds)), np.log(beds), np.log(discharges)))
    y = np.log(days / discharges)
    groups = np.array([r["state"] for r in records])
    model = sm.OLS(y, x).fit()
    targets = {
        "classical": model.bse,
        "hc0": model.HC0_se,
        "hc1": model.HC1_se,
        "hc2": model.HC2_se,
        "hc3": model.HC3_se,
        "crv1": model.get_robustcov_results(cov_type="cluster", groups=groups).bse,
        "hac:3": model.get_robustcov_results(cov_type="HAC", maxlags=3).bse,
    }
    # Independent observation-space cluster corrections on the actual reports.
    bread = model.normalized_cov_params
    scores = {2: [], 3: []}
    for g in np.unique(groups):
        z = x[groups == g]
        e = model.resid[groups == g]
        d, q = np.linalg.eigh(np.eye(len(z)) - z @ bread @ z.T)
        for kind, group_scores in scores.items():
            adjusted = q @ ((q.T @ e) / d ** ((kind - 1) / 2))
            group_scores.append(bread @ z.T @ adjusted)
    for kind, values in scores.items():
        scale = 1 if kind == 2 else (len(values) - 1) / len(values)
        targets[f"crv{kind}"] = np.sqrt(scale * np.square(values).sum(axis=0))
    draws = []
    for i in range(64):
        key = child(mix(np.array([42], dtype=np.uint64)), i)
        idx = (uniform(key, np.arange(len(y), dtype=np.uint64)) * len(y)).astype(int)
        draws.append(np.linalg.lstsq(x[idx], y[idx], rcond=None)[0])
    targets["bootstrap:64"] = np.std(draws, axis=0, ddof=1)
    errors = {}
    for method, target in targets.items():
        result = subprocess.run(
            [BIN / "desheor", "fit", DATA, method],
            text=True,
            capture_output=True,
            check=True,
        )
        params = list(csv.DictReader(io.StringIO(result.stdout)))
        if [r["term"] for r in params] != ["intercept", "log_beds", "log_discharges"]:
            raise ValueError("calibration term mismatch")
        errors[method] = max(
            difference([float(r["estimate"]) for r in params], model.params),
            difference([float(r["se"]) for r in params], target),
        )
    return {
        "max_abs_errors": errors,
        "coefficients": model.params.tolist(),
        "state_crv1_se": targets["crv1"].tolist(),
    }


def facts(records):
    def count(rows):
        return dict(
            reports=len(rows),
            providers=len({r["provider_ccn"] for r in rows}),
            **{
                name: sum(int(r[name]) for r in rows)
                for name in ("beds", "discharges", "ip_days", "total_costs")
            },
        )

    return {
        "full": count(records),
        "WI": count([r for r in records if r["state"] == "WI"]),
    }


def measure():
    full, rows, stdin = load()
    fit = calibration(full)
    threads = min(8, os.cpu_count() or 1)
    reference = run(rows)
    samples = {"python": []}
    checks = {"python": reference.tolist()}
    for _ in range(RUNS):
        start = time.perf_counter_ns()
        values = run(rows)
        samples["python"].append((time.perf_counter_ns() - start) / 1e6)
        if not np.array_equal(values, reference):
            raise ValueError("Python checksum changed")
    for label, n in [
        ("clang_serial", 1),
        ("rust_serial", 1),
        ("clang", threads),
        ("rust", threads),
    ]:
        if label.startswith("clang"):
            lines = output(BIN / "reference", str(n), stdin=stdin)
        else:
            lines = output(BIN / "kernel", DATA, RAYON_NUM_THREADS=str(n))
        samples[label] = []
        for line in lines.splitlines():
            ms, raw = line.split(" ", 1)
            values = json.loads(raw)
            difference(values, reference)
            if checks.setdefault(label, values) != values:
                raise ValueError(f"{label} checksum changed")
            samples[label].append(float(ms))
        if len(samples[label]) != RUNS:
            raise ValueError("missing timing samples")
    med = {k: statistics.median(v) for k, v in samples.items()}
    if (
        checks["rust_serial"] != checks["rust"]
        or checks["clang_serial"] != checks["clang"]
    ):
        raise ValueError("thread-dependent result")
    mac = platform.system() == "Darwin"
    return {
        "utc": datetime.now(UTC).isoformat(),
        "host": platform.platform(),
        "cpu": output("sysctl", "-n", "machdep.cpu.brand_string")
        if mac
        else platform.processor(),
        "logical_cpus": os.cpu_count(),
        "ram_bytes": os.sysconf("SC_PHYS_PAGES") * os.sysconf("SC_PAGE_SIZE"),
        "workers": threads,
        "rust": output("rustc", "-V"),
        "rustflags": os.environ.get("RUSTFLAGS"),
        "clang": output("clang", "--version").splitlines()[0],
        "cflags": os.environ.get("CFLAGS"),
        "python": platform.python_version(),
        "numpy": np.__version__,
        "scipy": scipy.__version__,
        "statsmodels": statsmodels.__version__,
        "Rscript": shutil.which("Rscript"),
        "data": DATA.name,
        "sha256": SHA,
        "empirical": facts(full),
        "log_los": fit,
        "workload": {
            "state": "WI",
            "draws": DRAWS,
            "seed": 42,
            "arms": [0, 1],
            "days": 365,
            "annual_force": 0.03,
            "los_half_width": 0.1,
            "admissions_per_draw": sum(r[2] for r in rows),
            "order": "draw, additional beds per site, metric",
            "metrics": [
                "wait_days",
                "delayed_fraction",
                "discounted_cost_usd",
                "discounted_bed_days",
            ],
        },
        "warmups": 1,
        "runs": RUNS,
        "samples_ms": samples,
        "median_ms": med,
        "speedup_vs_rust": {k: v / med["rust"] for k, v in med.items()},
        "speedup_vs_serial_rust": {k: v / med["rust_serial"] for k, v in med.items()},
        "checksums": checks,
        "max_abs_error_vs_rust": {
            k: difference(v, checks["rust"]) for k, v in checks.items()
        },
        "tolerance": LIMIT,
    }


def tables(record):
    rows = [
        "| Cohort | Reports | Beds | Discharges | Inpatient days | Days per discharge |",
        "|---|---:|---:|---:|---:|---:|",
    ]
    for label, key in [("Full extract", "full"), ("Wisconsin", "WI")]:
        v = record["empirical"][key]
        rows.append(
            f"| {label} | {v['reports']:,} | {v['beds']:,} | {v['discharges']:,} | "
            f"{v['ip_days']:,} | {v['ip_days'] / v['discharges']:.6f} |"
        )
    sim = np.asarray(record["checksums"]["rust"]).reshape(DRAWS, 2, 4).mean(axis=0)
    capacity = [
        "| Simulated capacity | Mean wait (minutes) | Delayed (%) | Discounted cost proxy (USD) | Discounted bed-days |",
        "|---|---:|---:|---:|---:|",
    ]
    for name, (wait, delayed, cost, days) in zip(
        ("Reported beds", "One extra per site"), sim, strict=True
    ):
        capacity.append(
            f"| {name} | {wait * 1440:.4f} | {100 * delayed:.4f} | {cost:,.4f} | {days:.6f} |"
        )
    n = record["workers"]
    perf = [
        "| Implementation | Workers | Median ms | Time / serial Rust | Time / parallel Rust | Max absolute error vs Rust |",
        "|---|---:|---:|---:|---:|---:|",
    ]
    for key, label, workers in [
        ("python", "Python NumPy + heapq", 1),
        ("clang_serial", "Clang C", 1),
        ("rust_serial", "Rust Rayon", 1),
        ("clang", "Clang C", n),
        ("rust", "Rust Rayon", n),
    ]:
        sample = record["samples_ms"][key]
        if len(sample) != RUNS or statistics.median(sample) != record["median_ms"][key]:
            raise ValueError("inconsistent benchmark median")
        error = difference(record["checksums"][key], record["checksums"]["rust"])
        if error != record["max_abs_error_vs_rust"][key]:
            raise ValueError("inconsistent recorded error")
        ms = record["median_ms"][key]
        serial = ms / record["median_ms"]["rust_serial"]
        parallel = ms / record["median_ms"]["rust"]
        if (
            serial != record["speedup_vs_serial_rust"][key]
            or parallel != record["speedup_vs_rust"][key]
        ):
            raise ValueError("inconsistent speedup")
        perf.append(
            f"| {label} | {workers} | {ms:.3f} | {serial:.3f}× | {parallel:.3f}× | {error:.4g} |"
        )
    return {"observed": rows, "capacity": capacity, "timings": perf}


def main():
    if sys.argv[1:] not in ([], ["--record"]):
        raise SystemExit("Usage: scripts/verify.sh [--record]")
    current = measure()
    print("Median ms", current["median_ms"])
    print("Max absolute errors", current["max_abs_error_vs_rust"])
    readme = ROOT / "README.md"
    text = readme.read_text()
    update = bool(sys.argv[1:])
    record = current if update else json.loads(RECORD.read_text())
    for k in ("sha256", "empirical", "workload", "tolerance", "runs"):
        if record[k] != current[k]:
            raise ValueError(f"stale record for {k}")
    difference(record["checksums"]["rust"], current["checksums"]["rust"])
    for name, rows in tables(record).items():
        start = f"<!-- {name} -->\n"
        end = f"\n<!-- /{name} -->"
        left, rest = text.split(start)
        old, right = rest.split(end)
        new = "\n".join(rows)
        if not update and old != new:
            raise ValueError(f"stale README table {name}")
        text = left + start + new + end + right
    if update:
        RECORD.write_text(json.dumps(record, indent=2, allow_nan=False) + "\n")
        readme.write_text(text)


if __name__ == "__main__":
    main()
