#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
shopt -s nullglob dotglob
files=(.github/workflows/*.{yml,yaml})
if (( ${#files[@]} )); then echo "Hosted workflows forbidden" >&2; exit 1; fi
junk=$(git ls-files -- '.status' '.prompt.txt' '.runner.sh' '.run.log' '.events.jsonl' '.last.md' '*.DONE' '*.log' '*.dta' 'target/*' '*/target/*' '__pycache__/*' '*/__pycache__/*' '.github/workflows/*.y*ml')
if [[ -n "$junk" ]]; then printf 'Tracked runner or CI files\n%s\n' "$junk" >&2; exit 1; fi
if [[ -z "${PYTHON:-}" ]]; then
    PYTHON=/tmp/sota-venv/bin/python
    [[ -x "$PYTHON" ]] || PYTHON=python3
fi
case "$(uname -m)" in
    arm64|aarch64) native=-mcpu=native ;;
    *) native=-march=native ;;
esac
export RUSTFLAGS="-C target-cpu=native"
export CFLAGS="-O3 $native -ffp-contract=off -std=c11 -Wall -Wextra -Werror -pthread"
export OPENBLAS_NUM_THREADS=1 VECLIB_MAXIMUM_THREADS=1 MKL_NUM_THREADS=1 OMP_NUM_THREADS=1
cargo fmt --all -- --check
cargo clippy --release --workspace --all-targets --locked -- -D warnings
cargo test --release --locked
cargo build --release --locked --bins --examples
target/release/examples/capacity >/dev/null
clang $CFLAGS benchmarks/reference.c -lm -o target/release/reference
"$PYTHON" benchmarks/check.py "$@"
