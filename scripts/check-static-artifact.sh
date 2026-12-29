#!/bin/sh
# ADR-09: the built public site must not contain Studio or code that calls the local API.
# Scans scripts only. The documentation text may name the API, and the browser tests watch the network.
# Usage: check-static-artifact.sh [folder]   Default: apps/site/out
#        check-static-artifact.sh --self-test   Proves that a polluted build is found.
set -eu
cd "$(dirname "$0")/.."

scan() {
  [ -d "$1/_next/static" ] || { echo "$1 is not a built site"; return 1; }
  if [ -e "$1/studio" ]; then echo "found a Studio page"; return 1; fi
  # Next.js itself contains the word localhost, so look for an address with a port.
  if grep -rlE --include='*.js' '127\.0\.0\.1|localhost:[0-9]|/v1/(query|schema|health)|Bearer |Authorization' "$1/_next/static"; then
    echo "these scripts contain local API code"
    return 1
  fi
}

if [ "${1:-}" = "--self-test" ]; then
  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT
  mkdir -p "$tmp/_next/static"
  echo 'console.log("fine")' > "$tmp/_next/static/a.js"
  scan "$tmp" > /dev/null || { echo "self-test: a clean build was refused"; exit 1; }
  for bad in 'fetch("http://127.0.0.1:8787")' 'fetch(base+"/v1/query")' 'h.set("Authorization",t)' '"http://localhost:8787"'; do
    echo "$bad" > "$tmp/_next/static/b.js"
    if scan "$tmp" > /dev/null; then echo "self-test: missed $bad"; exit 1; fi
  done
  rm "$tmp/_next/static/b.js"
  mkdir "$tmp/studio"
  if scan "$tmp" > /dev/null; then echo "self-test: missed a Studio page"; exit 1; fi
  echo "self-test OK"
else
  scan "${1:-apps/site/out}"
  echo "static artifact OK"
fi
