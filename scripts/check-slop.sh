#!/usr/bin/env bash
# Leftovers that tools and agents tend to leave behind. Usage: check-slop.sh [files...]
# (no arguments = every tracked text file).
set -euo pipefail
cd "$(dirname "$0")/.."

if (( $# )); then files=("$@"); else mapfile -t files < <(git ls-files); fi
rs=()
for f in "${files[@]}"; do
  [[ -f "$f" && "$f" == *.rs ]] && rs+=("$f")
done

fail=0
check() { # message, pattern, files...
  local msg=$1 pat=$2; shift 2
  (( $# )) || return 0
  local hits
  hits=$(grep -nHE "$pat" "$@" || true)
  if [[ -n "$hits" ]]; then
    echo "slop: $msg" >&2
    while IFS= read -r line; do printf '  %s\n' "$line"; done <<< "$hits" >&2
    fail=1
  fi
}

text=()
for f in "${files[@]}"; do
  [[ -f "$f" ]] && grep -Iq . "$f" 2>/dev/null && text+=("$f")
done

check "merge conflict marker" '^(<<<<<<<|>>>>>>>)( |$)' "${text[@]}"
check "debug macro left behind" '\bdbg!\(' "${rs[@]}"
check "comment narrates the change instead of the code (say why, or delete it)" \
  '//+ *(Added|Updated|Changed|Fixed|Removed|Refactored|Modified|New:|NEW:)\b' "${rs[@]}"
check "TODO/FIXME without an issue reference, e.g. TODO(#12)" '\b(TODO|FIXME|XXX|HACK)\b[^(]' "${rs[@]}"

exit "$fail"
