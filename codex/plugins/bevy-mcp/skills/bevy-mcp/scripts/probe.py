"""Check a bevy_mcp stdio executable and print project-local Codex TOML."""
import json
import re
import subprocess
import sys
import tomllib
from pathlib import Path


def probe(binary, args):
    command = str(Path(binary).resolve(strict=True))
    requests = [
        {"id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-11-25", "capabilities": {},
            "clientInfo": {"name": "bevy-probe", "version": "1.0"},
        }},
        {"method": "notifications/initialized"},
        {"id": 2, "method": "tools/list", "params": {}},
    ]
    # StdioPlugin processes newline-delimited requests synchronously until EOF.
    data = "".join(json.dumps({"jsonrpc": "2.0", **r}) + "\n" for r in requests)
    run = subprocess.run([command, *args], input=data, encoding="utf-8",
                         stdout=subprocess.PIPE, timeout=30, check=True)
    results = {}
    for line in run.stdout.splitlines():
        response = json.loads(line)
        if "error" in response:
            raise ValueError(response["error"])
        if "id" in response:
            results[response["id"]] = response["result"]
    server = results[1]["serverInfo"]["name"]
    tools = [tool["name"] for tool in results[2]["tools"]]
    name = re.sub(r"[^a-zA-Z0-9_-]+", "-", server).strip("-") or "bevy"
    config = {"command": command, "args": args, "cwd": str(Path.cwd()),
              "startup_timeout_sec": 30, "tool_timeout_sec": 120}
    lines = [f"[mcp_servers.{name}]"]
    lines.extend(f"{k} = {json.dumps(v, ensure_ascii=False)}" for k, v in config.items())
    snippet = "\n".join(lines)
    tomllib.loads(snippet)
    print(f"{server} ({len(tools)} tools): {', '.join(tools)}", file=sys.stderr)
    print(snippet)


if __name__ == "__main__":
    if len(sys.argv) < 2:
        sys.exit("Usage: python probe.py BINARY [ARGS ...]")
    try:
        probe(sys.argv[1], sys.argv[2:])
    except (OSError, subprocess.SubprocessError, ValueError, KeyError, TypeError) as exc:
        sys.exit(f"Bevy MCP probe failed: {exc}")
