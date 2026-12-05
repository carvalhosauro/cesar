#!/usr/bin/env bash
# File size ratchet. A Rust file may not exceed MAX_LINES, except the files listed in
# scripts/size-baseline.txt, which may not grow past their recorded size.
# When a baseline file shrinks, lower its number (or drop the line once it is under MAX_LINES).
set -euo pipefail
cd "$(dirname "$0")/.."

MAX_LINES=600
BASELINE=scripts/size-baseline.txt
fail=0

declare -A limit
while read -r path lines; do
  [[ -z "$path" || "$path" == \#* ]] && continue
  limit[$path]=$lines
done < "$BASELINE"

while IFS= read -r file; do
  n=$(wc -l < "$file")
  max=${limit[$file]:-$MAX_LINES}
  if (( n > max )); then
    echo "size: $file has $n lines (limit $max). Split it instead of growing it." >&2
    fail=1
  elif [[ -n "${limit[$file]:-}" ]] && (( n < max )); then
    echo "size: $file shrank to $n lines; lower its entry in $BASELINE to lock the gain." >&2
  fi
done < <(git ls-files '*.rs')

exit "$fail"
