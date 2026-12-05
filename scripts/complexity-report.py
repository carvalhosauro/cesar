#!/usr/bin/env python3
"""Per-function complexity table from rust-code-analysis-cli, in Markdown.

Usage: complexity-report.py [threshold] [changed-file ...] < metrics.jsonl
Reads one rust-code-analysis JSON document per line. Lists every function whose
cognitive or cyclomatic complexity exceeds the threshold; functions in the changed
files are marked. Informational only: clippy's cognitive_complexity is the gate.
Note: rust-code-analysis counts closures inside their parent function, which
inflates GTK signal handlers (connect_* closures).
"""

import json
import sys

threshold = float(sys.argv[1]) if len(sys.argv) > 1 else 15
changed = set(sys.argv[2:])


def functions(node, path):
    for space in node.get("spaces", []):
        if space["kind"] == "function" and space["name"] != "<anonymous>":
            m = space["metrics"]
            yield (
                path,
                space["name"],
                space["start_line"],
                int(m["cognitive"]["sum"]),
                int(m["cyclomatic"]["sum"]),
                space["end_line"] - space["start_line"] + 1,
            )
        yield from functions(space, path)


rows = []
for line in sys.stdin:
    line = line.strip()
    if line:
        unit = json.loads(line)
        rows.extend(functions(unit, unit["name"]))

over = sorted((r for r in rows if r[3] > threshold or r[4] > threshold), key=lambda r: -r[3])
print(f"### Complexity: {len(over)} of {len(rows)} functions over {threshold:g}\n")
print("| | function | cognitive | cyclomatic | lines |")
print("|---|---|---:|---:|---:|")
for path, name, line, cog, cyc, length in over:
    mark = "changed" if path in changed else ""
    print(f"| {mark} | `{path}:{line}` {name} | {cog} | {cyc} | {length} |")
