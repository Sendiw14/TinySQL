#!/bin/sh
# Generates docs/route-matrix.csv from the route tables in master prompt Section 7.
# --check: fail if the committed CSV is stale or the counts are not 11 public + 7 studio.
set -eu
cd "$(dirname "$0")/.."
src=docs/implementation/master-prompt.md
out=docs/route-matrix.csv
gen() {
  echo "route,app,status,wireframe,implementation,navigation_test"
  awk '
    /^### A\. Public STATIC site/ { app="site" }
    /^### B\. LOCAL Studio/       { app="studio" }
    /^### C\./                    { app="" }
    app != "" && /^\| `\// { split($0, f, "`"); print f[2] "," app }
  ' "$src" | while IFS=, read -r route app; do
    page="apps/$app/app${route%/}/page.tsx"
    [ -f "$page" ] || page=MISSING
    echo "$route,$app,IMPLEMENTED,docs/design/wireframes.md,$page,apps/$app/tests/$app.spec.ts"
  done
}
if [ "${1:-}" = "--check" ]; then
  tmp=$(mktemp); gen > "$tmp"
  site=$(grep -c ',site,' "$tmp"); studio=$(grep -c ',studio,' "$tmp")
  [ "$site" -eq 11 ] && [ "$studio" -eq 7 ] || { echo "route count wrong: site=$site studio=$studio"; rm -f "$tmp"; exit 1; }
  if grep MISSING "$tmp"; then rm -f "$tmp"; exit 1; fi
  cmp -s "$tmp" "$out" || { echo "$out is stale; run scripts/gen-route-matrix.sh"; rm -f "$tmp"; exit 1; }
  for r in $(cut -d, -f1 "$tmp" | tail -n +2); do
    grep -qF "### \`$r\`" docs/design/wireframes.md || { echo "no wireframe for $r"; rm -f "$tmp"; exit 1; }
  done
  rm -f "$tmp"; echo "route matrix OK: 11 site + 7 studio, all built and wireframed"
else
  gen > "$out"
fi
