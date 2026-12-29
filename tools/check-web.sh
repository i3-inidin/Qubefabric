#!/bin/sh
# Checks the types of the web interface, and that the scripts in dist, which are
# part of qf-web, are exactly what the compiler makes of the sources.
# With "write", dist is renewed.
set -eu
cd "$(dirname "$0")/../clients/web"

made=dist
[ "${1:-}" = write ] || made=$(mktemp -d)
npm exec --yes --package=typescript@7.0.2 -- tsc -p . --outDir "$made"
if [ "$made" != dist ]; then
    diff -r "$made" dist || {
        echo "error: clients/web/dist is out of date, run: sh tools/check-web.sh write"
        exit 1
    }
    rm -r "$made"
fi
