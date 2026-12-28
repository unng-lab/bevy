//! Opt-in MCP stdio runner for a headless Bevy App. Only the application's
//! allowlisted tools run, serially, on the world-owning thread.
#[cfg(feature = "capture")]
pub mod capture;
mod runtime;
use bevy_app::{App, AppExit, Plugin};
pub use runtime::*;
pub use serde_json::{json, Value};
use std::io::{self, BufRead, Write};

const MAX_LINE: u64 = 1024 * 1024;

pub type Handler<T = Value> = fn(&mut App, &str, &Value) -> Result<T, String>;

/// Optional PNG content returned alongside structured metadata.
pub struct ToolResult {
    pub data: Value,
    pub png: Option<Vec<u8>>,
}

impl From<Value> for ToolResult {
    fn from(data: Value) -> Self {
        Self { data, png: None }
    }
}

impl ToolResult {
    fn encode(self) -> Value {
        use base64::{engine::general_purpose::STANDARD, Engine};
        let mut content = vec![json!({"type":"text","text":self.data.to_string()})];
        if let Some(bytes) = self.png {
            content
                .push(json!({"type":"image","mimeType":"image/png","data":STANDARD.encode(bytes)}));
        }
        json!({"content":content,"isError":false})
    }
}

/// A tool catalog with closed, flat object schemas. Supported properties
/// are bounded integers, booleans, and strings with an explicit enum.
pub struct StdioPlugin<T = Value> {
    pub name: &'static str,
    pub version: &'static str,
    pub tools: fn() -> Vec<Value>,
    pub call: Handler<T>,
}

pub fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({"name":name,"description":description,"inputSchema":{
        "type":"object","properties":properties,"required":required,"additionalProperties":false}})
}

fn validate(schema: &Value, args: &Value) -> Result<(), String> {
    let args = args.as_object().ok_or("Expected an object")?;
    for name in schema["required"].as_array().ok_or("Invalid tool schema")? {
        let k = name.as_str().ok_or("Invalid key")?;
        if !args.contains_key(k) {
            return Err(format!("Missing {k}"));
        }
    }
    for (key, v) in args {
        let spec = &schema["properties"][key];
        let ok = match spec["type"].as_str() {
            Some("integer") => v.as_i64().is_some_and(|n| {
                spec["minimum"].as_i64().is_some_and(|lo| n >= lo)
                    && spec["maximum"].as_i64().is_some_and(|hi| n <= hi)
            }),
            Some("string") => {
                v.is_string() && spec["enum"].as_array().is_some_and(|s| s.contains(v))
            }
            Some("boolean") => v.is_boolean(),
            _ => false,
        };
        if !ok {
            return Err(format!("Invalid or unexpected argument {key}"));
        }
    }
    Ok(())
}

fn error(id: &Value, code: i64, msg: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":msg}})
}

impl<T: Into<ToolResult>> StdioPlugin<T> {
    fn request(&self, app: &mut App, tools: &[Value], ready: &mut bool, q: Value) -> Option<Value> {
        let id = &q["id"];
        if q["jsonrpc"] != "2.0"
            || !q["method"].is_string()
            || q.get("id")
                .is_some_and(|v| !v.is_string() && !v.is_number())
        {
            return Some(error(&Value::Null, -32600, "Invalid request"));
        }
        q.get("id")?; // Notifications have no reply and cannot invoke tools.
        let p = &q["params"];
        let result = match q["method"].as_str()? {
            "initialize" => {
                let ver = match p["protocolVersion"].as_str() {
                    Some(v @ ("2024-11-05" | "2025-03-26" | "2025-06-18")) => v,
                    _ => "2025-11-25",
                };
                *ready = true;
                json!({"protocolVersion":ver,"capabilities":{"tools":{"listChanged":false}},
                    "serverInfo":{"name":self.name,"version":self.version}})
            }
            "ping" => json!({}),
            _ if !*ready => return Some(error(id, -32002, "Initialize first")),
            "tools/list" => json!({"tools":tools}),
            "tools/call" => {
                let Some(t) = tools.iter().find(|t| t["name"] == p["name"]) else {
                    return Some(error(id, -32602, "Unknown tool"));
                };
                let empty = json!({});
                let args = p.get("arguments").unwrap_or(&empty);
                let name = t["name"].as_str()?;
                match validate(&t["inputSchema"], args).and_then(|_| (self.call)(app, name, args)) {
                    Ok(data) => data.into().encode(),
                    Err(msg) => json!({"content":[{"type":"text","text":msg}],"isError":true}),
                }
            }
            _ => return Some(error(id, -32601, "Method not found")),
        };
        Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
    }

    fn serve(&self, app: &mut App) -> io::Result<()> {
        use io::Read;
        let tools = (self.tools)();
        let mut ready = false;
        let mut input = io::stdin().lock();
        let mut line = Vec::new();
        loop {
            line.clear();
            let n = input
                .by_ref()
                .take(MAX_LINE + 1)
                .read_until(b'\n', &mut line)?;
            if n == 0 {
                return Ok(());
            }
            if n as u64 > MAX_LINE {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Request too large",
                ));
            }
            let reply = match serde_json::from_slice(&line) {
                Ok(q) => self.request(app, &tools, &mut ready, q),
                Err(_) => Some(error(&Value::Null, -32700, "Parse error")),
            };
            if let Some(msg) = reply {
                let mut out = io::stdout().lock();
                writeln!(out, "{msg}")?;
                out.flush()?;
            }
        }
    }
}

impl<T: Into<ToolResult> + 'static> Plugin for StdioPlugin<T> {
    fn build(&self, app: &mut App) {
        let runner = Self {
            name: self.name,
            version: self.version,
            tools: self.tools,
            call: self.call,
        };
        app.set_runner(move |mut app| {
            app.finish();
            app.cleanup();
            match runner.serve(&mut app) {
                Ok(()) => AppExit::Success,
                Err(e) => {
                    eprintln!("MCP transport: {e}");
                    AppExit::error()
                }
            }
        });
    }
}
