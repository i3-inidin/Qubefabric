#!/bin/sh
# Keeps source files small: a hint from 300 lines, an error from 500 lines.
set -eu
cd "$(dirname "$0")/.."

git ls-files --cached --others --exclude-standard -- '*.rs' '*.ts' '*.sh' | {
    failed=0
    while IFS= read -r file; do
        [ -f "$file" ] || continue
        lines=$(wc -l < "$file")
        if [ "$lines" -ge 500 ]; then
            echo "error: $file has $lines lines (limit 500)"
            failed=1
        elif [ "$lines" -ge 300 ]; then
            echo "hint: $file has $lines lines"
        fi
    done
    exit "$failed"
}
