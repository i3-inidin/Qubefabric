#!/bin/sh
# Runs all quality checks. The first failure stops the run.
set -eu
cd "$(dirname "$0")/.."

sh tools/check-size.sh

if [ ! -f Cargo.toml ]; then
    echo "no Rust workspace yet, only file sizes were checked"
    exit 0
fi

cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
