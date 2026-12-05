#!/usr/bin/env bash
# CPU profile of Cesar with call stacks while a benchmark scenario runs.
#   scripts/profile.sh SCENARIO [SECONDS]     e.g. scripts/profile.sh video 15
# Needs kernel.perf_event_paranoid <= 1 (sudo sysctl kernel.perf_event_paranoid=1) and a
# `--profile profiling` build (bench.py builds it). Writes docs/perf/profiles/<date>-<scenario>.txt
# with the time per library and the top symbols of the UI process, self and inclusive.
set -euo pipefail
cd "$(dirname "$0")/.."

scenario=${1:?usage: profile.sh SCENARIO [SECONDS]}
seconds=${2:-15}
if (( $(cat /proc/sys/kernel/perf_event_paranoid) > 1 )); then
  echo "perf sem pilhas: rode 'sudo sysctl kernel.perf_event_paranoid=1'" >&2
  exit 1
fi
# Symbol lookups over the network make perf report hang for minutes.
export DEBUGINFOD_URLS=

out_dir=docs/perf/profiles
mkdir -p "$out_dir"
data=$(mktemp --tmpdir="${HOME}/.cache" cesar-perf.XXXXXX.data)
trap 'rm -f "$data"' EXIT

python3 scripts/bench.py --no-build "$scenario" --label "profile-$scenario" > /dev/null &
bench=$!

# Wait for the page to be up: the scenario's first seconds are startup and loading.
# The benchmark's Cesar is the one started with CESAR_INSTANCE=bench (not the browser in use).
bench_pid() {
  local p
  for p in $(pgrep -x cesar); do
    tr '\0' '\n' < "/proc/$p/environ" 2> /dev/null | grep -qx 'CESAR_INSTANCE=bench' && { echo "$p"; return; }
  done
}
for _ in $(seq 100); do
  pid=$(bench_pid || true)
  [[ -n "$pid" ]] && break
  sleep 0.1
done
[[ -n "${pid:-}" ]] || { echo "Cesar não abriu" >&2; exit 1; }
sleep "${PROFILE_DELAY:-12}"
pids=$(ps -o pid= --ppid "$pid" | tr -s ' \n' ',' | sed 's/^,//;s/,$//')
perf record -F 499 -g -p "$pid${pids:+,$pids}" -o "$data" -- sleep "$seconds" 2> "$data.log" || true
# perf exits non-zero when the app quits before the end; the samples taken still count.
[[ -s "$data" ]] || { cat "$data.log" >&2; exit 1; }
rm -f "$data.log"
wait "$bench" || true

report="$out_dir/$(date +%F)-$scenario.txt"
# head closes the pipes early; that is not a failure here.
set +o pipefail
{
  echo "# perf: $scenario, ${seconds}s, commit $(git rev-parse --short HEAD)"
  echo "## Time per process"
  perf report -i "$data" --no-inline --stdio --sort comm --no-children -g none 2> /dev/null | grep -v '^#' | grep -v '^$' | head -15
  echo "## UI process (cesar): per library"
  perf report -i "$data" --no-inline --comms cesar --stdio --sort dso --no-children -g none 2> /dev/null | grep -v '^#' | grep -v '^$' | head -15
  echo "## UI process: top symbols, self"
  perf report -i "$data" --no-inline --comms cesar --stdio --sort sym --no-children -g none 2> /dev/null | grep -v '^#' | grep -v '^$' | head -25
  echo "## UI process: top symbols, inclusive"
  perf report -i "$data" --no-inline --comms cesar --stdio --sort sym --children -g none 2> /dev/null | grep -v '^#' | grep -v '^$' | head -40
} > "$report"
echo "$report"
