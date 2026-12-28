# bevy_mcp

## Codex integration

Run `./codex/install.ps1` from the fork root in PowerShell, or run
`codex plugin marketplace add ./codex` followed by
`codex plugin add bevy-mcp@bevy-local`. Keep this checkout for updates.
Open a new session to use `$bevy-mcp` for connection checks and game control
or `$bevy-mcp-dev` for handler development.

Each trusted game project owns its stdio command and optional game skills
in `.agents/skills/`. From the game's working directory, run
`python <fork>/codex/plugins/bevy-mcp/skills/bevy-mcp/scripts/probe.py <binary> [args...]`
with Python 3.11+ and the program's headless arguments. The probe lists tools
and prints a project-specific TOML section for local `.codex/config.toml`.
Review it before merging. Keep machine paths out of version control.
Restart the session in the game project to load the server.

## Runner

An opt-in stdio MCP runner for a headless Bevy 0.20.1 app. It owns the app runner
and calls explicitly registered handlers on the world-owning thread. There is no
HTTP server, unrestricted ECS mutation, file tool or process launcher.

```rust
use bevy_app::App;
use bevy_mcp::{json, tool, StdioPlugin};

fn main() {
    App::new().add_plugins(StdioPlugin {
        name: "example",
        version: "0.1.0",
        tools: || vec![tool("count_entities", "Return entity count", json!({}), &[])],
        call: |app, _, _| Ok(json!({"entities":app.world().entities().len()})),
    }).run();
}
```

Connect an MCP client using this program as the stdio command. The runner
supports initialization, ping, tool discovery and synchronous tool calls.
Input objects are closed. Properties may be bounded integers, booleans or
strings with an explicit enum. Each request is limited to 1 MiB. Keep
stdout dedicated to the protocol. Send diagnostic messages to stderr.

The runner does not tick on its own. Insert resources before calling
`run()` and advance simulation explicitly inside a handler. Do not combine
with a window/event-loop runner. The plugin does not turn an already
running game into a server.

For a tool that returns a rendered frame, use a handler returning
`Result<bevy_mcp::ToolResult, String>` and construct
`ToolResult { data: metadata, png: Some(png_bytes) }`. The runner emits
one JSON text block and a standard MCP image block with base64 PNG data.
Text-only tools can still return a JSON value, or convert it with `.into()`.
