#!/bin/sh
# Fails when a source file grows past its line limit. Files already over the limit are
# listed in a budget file and may only shrink. Run from the repository root.
#   scripts/size-budget.sh [budget-file]
set -eu

budget=${1:-scripts/size-budget.txt}
failed=0

limit_for() {
  case "$1" in
    */tests/* | */__tests__/* | *.test.ts | *.test.tsx) echo "" ;;
    crates/*/src/*.rs | host/service/src/*.rs) echo 400 ;;
    web/src/*.ts | web/src/*.tsx | apps/*/web/*.ts | apps/*/web/*.tsx | host/web/*.ts | host/web/*.tsx | shared/web/*.ts | shared/web/*.tsx) echo 250 ;;
    web/src/*.css | apps/*/web/*.css | host/web/*.css | shared/web/*.css) echo 300 ;;
    *) echo "" ;;
  esac
}

allowed_for() {
  awk -v file="$1" '$1 == file { print $2 }' "$budget"
}

for file in $(git ls-files 'crates/*/src/*.rs' 'host/service/src/*.rs' 'web/src/*' 'apps/*/web/*' 'host/web/*' 'shared/web/*'); do
  limit=$(limit_for "$file")
  [ -n "$limit" ] || continue
  lines=$(wc -l < "$file" | tr -d ' ')
  allowed=$(allowed_for "$file")
  if [ -n "$allowed" ]; then
    if [ "$lines" -gt "$allowed" ]; then
      echo "$file has $lines lines; its budget is $allowed. Split it instead of growing it." >&2
      failed=1
    elif [ "$lines" -le "$limit" ]; then
      echo "$file is back under $limit lines. Remove it from $budget." >&2
      failed=1
    elif [ "$lines" -lt "$allowed" ]; then
      echo "$file shrank to $lines lines. Lower its entry in $budget to $lines."
    fi
  elif [ "$lines" -gt "$limit" ]; then
    echo "$file has $lines lines; the limit is $limit. Split it by responsibility." >&2
    failed=1
  fi
done

awk '!/^#/ && NF { print $1 }' "$budget" | while read -r file; do
  if [ ! -f "$file" ]; then
    echo "$budget lists $file, which no longer exists. Remove it." >&2
    exit 1
  fi
done || failed=1

exit "$failed"
