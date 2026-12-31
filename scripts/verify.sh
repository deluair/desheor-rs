#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
shopt -s nullglob dotglob
files=(.github/workflows/*.{yml,yaml})
if (( ${#files[@]} )); then echo "Hosted workflows forbidden" >&2; exit 1; fi
cargo fmt --all -- --check
cargo clippy --release --workspace --all-targets --locked -- -D warnings
cargo test --release --locked
cargo build --release --locked --bins
clang -O3 -ffp-contract=off -std=c11 -Wall -Wextra -Werror benchmarks/reference.c -lm -o target/release/reference
python3 benchmarks/check.py
