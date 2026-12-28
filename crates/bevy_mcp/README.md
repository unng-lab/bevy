# bevy_mcp

## Codex integration

Run `./codex/install.ps1` from the fork root in PowerShell 7 with Cargo and Codex
on PATH. It builds the standalone `bevy_engine` example, snapshots Cargo workspace
metadata and installs the plugin. Repeat after changing manifests, rebuilding the
server, moving the checkout or cleaning target. Start a new Codex session.

Use `$bevy-mcp` to navigate the engine and inspect the minimal headless App.
Use `$bevy-mcp-dev` to extend the server in this fork. No project configuration
is needed. ECS and schedule queries describe only the server's own App.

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
