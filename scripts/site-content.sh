#!/bin/sh
# Generates apps/site/content from the real engine, so the site never shows invented output.
# --check: fail if the committed files are stale.
set -eu
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cargo run --quiet -p tinysql-engine --example anatomy > "$tmp/anatomy.json"
cargo run --quiet -p tinysql-cli -- shell --create --allow-unsupported-fs "$tmp/demo.tinydb" \
  < examples/demo.sql > "$tmp/demo-output.txt" 2> /dev/null
# Reopening shows that the rows were saved.
echo 'SELECT * FROM students WHERE year = 2026 ORDER BY id;' |
  cargo run --quiet -p tinysql-cli -- shell --allow-unsupported-fs "$tmp/demo.tinydb" > "$tmp/reopen-output.txt" 2> /dev/null
for f in anatomy.json demo-output.txt reopen-output.txt; do
  if [ "${1:-}" = "--check" ]; then
    cmp -s "$tmp/$f" "apps/site/content/$f" || { echo "apps/site/content/$f is stale; run scripts/site-content.sh"; exit 1; }
  else
    cp "$tmp/$f" "apps/site/content/$f"
  fi
done
echo "site content OK"
