#!/usr/bin/env python3
"""Call one Cesar agent tool through cesar-mcp, as an MCP client would.

usage: agent-call.py TOOL ['{"json":"args"}']   (CESAR_MCP overrides the binary path)
Prints the text contents; images are summarised (size in bytes).
"""
import base64, json, os, subprocess, sys

def call(tool, args=None, binary=None):
    binary = binary or os.environ.get("CESAR_MCP") or os.path.join(os.path.dirname(__file__), "..", "target", "debug", "cesar-mcp")
    msgs = [
        {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "agent-call", "version": "1"}}},
        {"jsonrpc": "2.0", "method": "notifications/initialized"},
        {"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": tool, "arguments": args or {}}},
    ]
    out = subprocess.run([binary], input="".join(json.dumps(m) + "\n" for m in msgs), capture_output=True, text=True, timeout=200).stdout
    replies = [json.loads(l) for l in out.splitlines() if l.strip()]
    return next(r for r in replies if r.get("id") == 2)["result"]

def show(result):
    for c in result["content"]:
        if c["type"] == "text":
            print(c["text"])
        else:
            print(f"<image {c['mimeType']} {len(base64.b64decode(c['data']))} bytes>")
    return 1 if result.get("isError") else 0

if __name__ == "__main__":
    tool = sys.argv[1]
    args = json.loads(sys.argv[2]) if len(sys.argv) > 2 else {}
    sys.exit(show(call(tool, args)))
