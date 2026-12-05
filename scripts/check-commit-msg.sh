#!/usr/bin/env bash
# Conventional Commits subject line. Usage: check-commit-msg.sh <commit-msg-file>
set -euo pipefail

subject=$(head -n1 "$1")
[[ "$subject" =~ ^(Merge|Revert|fixup!|squash!) ]] && exit 0

re='^(feat|fix|docs|style|refactor|perf|test|build|ci|chore|revert)(\([a-z0-9._/-]+\))?!?: .+'
if [[ ! "$subject" =~ $re ]]; then
  echo "commit-msg: subject must follow Conventional Commits, e.g. 'fix(store): keep backup on error'" >&2
  echo "  got: $subject" >&2
  exit 1
fi
if (( ${#subject} > 100 )); then
  echo "commit-msg: subject is ${#subject} chars; keep it at 100 or less" >&2
  exit 1
fi
