"""Route stdio to the registered game containing the current working directory."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tomllib

HOME = Path(os.environ.get("CODEX_HOME") or Path.home() / ".codex")
REGISTRY = HOME / "bevy-mcp-projects.json"


def discover(cwd):
    for root in (cwd, *cwd.parents):
        manifest = root / "Cargo.toml"
        if not manifest.is_file():
            continue
        with manifest.open("rb") as f:
            config = tomllib.load(f).get("package", {}).get("metadata", {}).get("bevy-mcp")
        if config is not None:
            binary = (root / config["binary"]).resolve()
            if not binary.is_relative_to(root):
                raise ValueError("The executable must be inside the project")
            return root, binary
    return None


def inactive(reason):
    # No game, no tools. Keep Codex's plugin handshake valid outside Bevy projects.
    for line in sys.stdin.buffer:
        msg = json.loads(line)
        if "id" not in msg:
            continue
        method = msg.get("method")
        reply = {"jsonrpc": "2.0", "id": msg["id"]}
        if method == "initialize":
            reply["result"] = {
                "protocolVersion": msg["params"]["protocolVersion"],
                "serverInfo": {"name": "bevy-game", "version": "0.4.0"},
                "capabilities": {"tools": {}}, "instructions": reason,
            }
        elif method in ("tools/list", "ping"):
            reply["result"] = {"tools": []} if method == "tools/list" else {}
        else:
            reply["error"] = {"code": -32601, "message": reason}
        print(json.dumps(reply), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--register", type=Path, help="Register one trusted game directory")
    parser.add_argument("--check", action="store_true", help="Print selected game without running it")
    args = parser.parse_args()
    projects = json.loads(REGISTRY.read_text(encoding="utf-8")) if REGISTRY.exists() else {}
    try:
        selected = discover((args.register or Path.cwd()).resolve())
    except (OSError, ValueError, TypeError, KeyError) as err:
        if args.check or args.register:
            sys.exit(str(err))
        return inactive("Invalid project metadata")
    reason = "No Cargo package with package.metadata.bevy-mcp"
    if selected:
        root, binary = selected
        reason = "Build the registered game or register its executable first"
        if args.register:
            if not binary.is_file():
                sys.exit(f"Missing game: {binary}")
            projects[str(root)] = str(binary)
            REGISTRY.parent.mkdir(parents=True, exist_ok=True)
            tmp = REGISTRY.with_suffix(f".{os.getpid()}.tmp")
            tmp.write_text(json.dumps(projects, indent=2), encoding="utf-8")
            tmp.replace(REGISTRY)
        if projects.get(str(root)) == str(binary) and binary.is_file():
            if args.check or args.register:
                print(f"{root} -> {binary} --mcp")
                return
            os.chdir(root)
            if os.name == "nt":
                # Explicit handles preserve the MCP pipes when the game uses the GUI subsystem.
                sys.exit(subprocess.call(
                    [str(binary), "--mcp"], stdin=sys.stdin, stdout=sys.stdout,
                    stderr=sys.stderr, creationflags=subprocess.CREATE_NO_WINDOW,
                ))
            os.execv(binary, [str(binary), "--mcp"])
    if args.check or args.register:
        sys.exit(reason)
    inactive(reason)


if __name__ == "__main__":
    main()
