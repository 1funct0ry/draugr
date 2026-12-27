#!/usr/bin/env bash
# Builds everything GitHub Pages serves into dist/:
#   dist/book/  the mdBook site
#   dist/web/   the designed site
set -euo pipefail
cd "$(dirname "$0")/.."

rm -rf dist
mkdir -p dist

# mdBook only logs a broken {{#include}}, so fail on any logged error.
log=$(mktemp)
trap 'rm -f "$log"' EXIT
mdbook build site --dest-dir "$PWD/dist/book" 2>&1 | tee "$log"
if grep -qF '[ERROR]' "$log"; then
    exit 1
fi

cargo run --quiet -p draugr-web -- dist/web
cp site/pages/index.html site/pages/404.html dist/
