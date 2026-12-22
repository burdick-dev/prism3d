#!/bin/sh
# Prove the web LCOV assembler includes measurements from both source layouts.
set -eu

assembler="$PWD/scripts/web-coverage.ts"
fixture=$(mktemp -d)
trap 'rm -rf "$fixture"' EXIT
cd "$fixture"

app=apps/sample/web/src/elements
mkdir -p "$app" web/src
printf 'export const ready = 1;\n' > web/src/old.ts
printf 'export const ready = 2;\n' > "$app/measured.ts"
printf '// No test imports this file.\nexport const ready = 3;\n' > "$app/unmeasured.ts"
printf 'SF:src/old.ts\nDA:1,2\nLF:1\nLH:1\nend_of_record\n' > legacy.info
printf 'SF:%s/measured.ts\nDA:1,3\nLF:1\nLH:1\nend_of_record\n' "$app" > elements.info
cp legacy.info original.info

if bun "$assembler" legacy.info missing.info >/dev/null 2>&1; then
  printf 'An explicitly requested missing element report must fail.\n' >&2
  exit 1
fi
cmp original.info legacy.info

bun "$assembler" legacy.info elements.info
awk -F: '
  $1 == "SF" { file = $2; line = hits = lines = covered = "" }
  $1 == "DA" { split($2, data, ","); line = data[1]; hits = data[2] }
  $1 == "LF" { lines = $2 }
  $1 == "LH" { covered = $2 }
  /^end_of_record$/ { print file, line, hits, lines, covered }
' legacy.info | LC_ALL=C sort > actual

printf '%s\n' \
  "$app/measured.ts 1 3 1 1" \
  "$app/unmeasured.ts 2 0 1 0" \
  "web/src/old.ts 1 2 1 1" > expected
diff -u expected actual
