# bevy_mcp

The game executable owns the MCP session. The SDK provides the stdio runner,
read-only ECS inspection and optional snapshot rendering. Use the same fork
revision for Bevy and bevy_mcp. Check for a single bevy_app with `cargo tree -i bevy_app`.

## Codex integration

Declare the built executable relative to the game's package directory.

```toml
[package.metadata.bevy-mcp]
binary = "dist/MyGame.exe"
```

Build the game with its assets. In PowerShell 7 with Python 3.11+ and Codex
on PATH, run `./codex/install.ps1 -Project <trusted-game-directory>` from
the fork. Keep the checkout available. To register another built project
use `python -I codex/plugins/bevy-mcp/scripts/launch.py --register <directory>`.
Registration records the resolved directory and executable in the user's
CODEX_HOME/bevy-mcp-projects.json. Review the build before registering it.
Removing the entry disables future launches for this project.

Open a new Codex session in the project. The bevy-game launcher looks up the
nearest declared package and passes stdio to its registered executable with
`--mcp`. Other workspaces expose no game tools. Use the launch script with
`--check` from the game directory for diagnostics. Reconnect after rebuilding.
No separate engine process or project-specific Codex configuration is needed.

## Capture feature

Enable `bevy_mcp/capture` for 1280×720 PNG and silent H.264 recording.
Install FFmpeg with libx264 on PATH for video. Each render starts the same
executable with `--mcp-view` and an isolated working directory.

1. Before normal startup check `bevy_mcp::requested()` for the stdio path.
   Keep game state and a `capture::View` in the session. Extend the tool
   catalog with `capture::tools(prefix, targets, coordinate_schema)`.
2. Route camera changes to Camera::change with a game-specific target resolver.
   For a frame or clip call View::render with the validated arguments, current
   tick, JSON context, child flags and a function serializing the snapshot.
   Poll or cancel via View::status. Dropping the View cancels pending work.
3. When `capture::rendering()` is true, use a hidden window with physical size
   WIDTH × HEIGHT. Call capture::load once to consume stdin. Restore the
   returned snapshot and use capture::shot().context for game-specific state.
   Advance to Shot::tick(frame), apply Shot::yaw(frame) in radians and
   the camera parameters, then call capture::capture once per frame starting
   at zero. The SDK accounts for shader warmup, readback order and encoder exit.
4. Keep child saves and audio disabled. Outputs are stored under
   `previews/<prefix>-mcp/<job>/` relative to the server working directory.
   Playback FPS is configurable from 2 to 60. The parent world remains unchanged.

Use `inspection_tools()` and `inspect(app, name)` together for bevy_world
and bevy_schedules. These inspect the host App, not its render child.
Run `cargo test -p bevy_mcp --features capture --lib` for SDK checks.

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
        call: |app, _, _| Ok(json!({"entities":app.world().entities().count_spawned()})),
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
