#!/bin/sh
# Runs all quality checks. Every check runs, so one run shows all findings.
set -u
cd "$(dirname "$0")/.." || exit 1

failed=""
check() {
    name=$1
    shift
    echo "== $name"
    "$@" || failed="$failed $name"
}

check size sh tools/check-size.sh
check web sh tools/check-web.sh
check files node tests/web/files.mjs
check format cargo fmt --all --check
check lint cargo clippy --workspace --all-targets --locked -- -D warnings
check test cargo test --workspace --locked
check docs env RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked

if [ -n "$failed" ]; then
    echo "failed:$failed"
    exit 1
fi
echo "all checks passed"
