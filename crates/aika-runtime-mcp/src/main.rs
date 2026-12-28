//! MCP (stdio) adapter for the AIKA Runtime IPC.
//!
//! Speaks the Model Context Protocol over stdin/stdout and forwards tool calls
//! to the in-process runtime through the named pipe documented in
//! `docs/runtime/IPC_PROTOCOL.md`. stdout is reserved for MCP frames; all
//! logging goes to stderr.

use aika_runtime::ipc::{PipeClient, Request, PROTOCOL_VERSION};
use clap::Parser;
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::time::Duration;

/// JSON-RPC / MCP error codes.
mod rpc {
    pub const PARSE_ERROR: i64 = -32700;
    pub const METHOD_NOT_FOUND: i64 = -32601;
}

#[derive(Parser, Debug)]
#[command(
    name = "aika-runtime-mcp",
    version,
    about = "MCP stdio adapter for the AIKA Runtime"
)]
struct Cli {
    /// Process id of the game/runtime (defaults to auto-discovery via the pipe).
    #[arg(long)]
    pid: Option<u32>,
    /// Connection and request timeout in milliseconds.
    #[arg(long, default_value = "3000")]
    timeout_ms: u64,
}

/// Pids that currently own an `aika-runtime-<pid>` pipe.
fn discover_pids() -> Vec<u32> {
    let mut pids = Vec::new();
    if let Ok(entries) = std::fs::read_dir(r"\\.\pipe\") {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if let Some(pid) = name.strip_prefix("aika-runtime-") {
                if let Ok(pid) = pid.parse::<u32>() {
                    pids.push(pid);
                }
            }
        }
    }
    pids.sort_unstable();
    pids.dedup();
    pids
}

/// Lazily connected IPC link with one reconnect attempt on disconnection.
struct RuntimeLink {
    explicit_pid: Option<u32>,
    timeout: Duration,
    client: Option<PipeClient>,
    connected_pid: Option<u32>,
}

impl RuntimeLink {
    fn new(explicit_pid: Option<u32>, timeout: Duration) -> Self {
        Self {
            explicit_pid,
            timeout,
            client: None,
            connected_pid: None,
        }
    }

    fn resolve_pid(&self) -> Result<u32, String> {
        if let Some(pid) = self.explicit_pid {
            return Ok(pid);
        }
        match discover_pids().as_slice() {
            [pid] => Ok(*pid),
            [] => Err("no aika-runtime pipe found; start the runtime or pass --pid".to_string()),
            many => Err(format!(
                "multiple runtimes found ({}); pass --pid",
                many.iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        }
    }

    fn connect(&mut self) -> Result<(), String> {
        let pid = self.resolve_pid()?;
        let mut client = PipeClient::connect_to_pid(pid, self.timeout)
            .map_err(|e| format!("cannot connect to aika-runtime of pid {pid}: {e}"))?;
        let hello = Request {
            id: 0,
            method: "runtime.hello".to_string(),
            params: json!({ "protocol_version": PROTOCOL_VERSION }),
        };
        let response = client
            .request(&hello)
            .map_err(|e| format!("handshake failed for pid {pid}: {e}"))?;
        if let Some(error) = response.error {
            return Err(format!(
                "handshake rejected: {}: {}",
                error.code, error.message
            ));
        }
        let version = response
            .result
            .as_ref()
            .and_then(|r| r.get("protocol_version"))
            .and_then(Value::as_u64);
        if version != Some(PROTOCOL_VERSION as u64) {
            return Err(format!(
                "protocol mismatch: runtime speaks {version:?}, adapter speaks {PROTOCOL_VERSION}"
            ));
        }
        self.client = Some(client);
        self.connected_pid = Some(pid);
        Ok(())
    }

    fn request_once(&mut self, method: &str, params: Value) -> Result<Value, String> {
        if self.client.is_none() {
            self.connect()?;
        }
        let client = self.client.as_mut().expect("connected above");
        let request = Request {
            id: 1,
            method: method.to_string(),
            params,
        };
        match client.request(&request) {
            Ok(response) => {
                if let Some(error) = response.error {
                    return Err(format!("{}: {}", error.code, error.message));
                }
                Ok(response.result.unwrap_or(Value::Null))
            }
            Err(err) => Err(format!("__ipc__{err}")),
        }
    }

    /// One request; on an IPC failure the stale connection is dropped and the
    /// call is retried once against a fresh connection.
    fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        match self.request_once(method, params.clone()) {
            Err(err) if err.starts_with("__ipc__") => {
                self.client = None;
                self.connected_pid = None;
                self.request_once(method, params)
                    .map_err(|e| e.trim_start_matches("__ipc__").to_string())
            }
            other => other,
        }
    }
}

struct Tool {
    name: &'static str,
    description: &'static str,
    schema: fn() -> Value,
    method: &'static str,
    params: fn(&Value) -> Result<Value, String>,
}

fn empty_schema() -> Value {
    json!({ "type": "object", "properties": {}, "additionalProperties": false })
}

fn no_params(_: &Value) -> Result<Value, String> {
    Ok(Value::Null)
}

fn required_str(args: &Value, field: &str) -> Result<String, String> {
    args.get(field)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("missing required string field '{field}'"))
}

fn string_schema(fields: &[(&str, &str)]) -> Value {
    let mut props = serde_json::Map::new();
    for (name, desc) in fields {
        props.insert(
            (*name).to_string(),
            json!({ "type": "string", "description": desc }),
        );
    }
    json!({
        "type": "object",
        "properties": props,
        "required": fields.iter().map(|(n, _)| n.to_string()).collect::<Vec<_>>(),
        "additionalProperties": false
    })
}

fn tail_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "pattern": { "type": "string", "description": "Event id prefix filter, e.g. client.tick" },
            "duration_ms": { "type": "integer", "minimum": 1, "maximum": 10000, "description": "Collection window (default 1000)" },
            "max_events": { "type": "integer", "minimum": 1, "maximum": 1000, "description": "Maximum events returned (default 32)" }
        },
        "additionalProperties": false
    })
}

fn tail_params(args: &Value) -> Result<Value, String> {
    let pattern = args.get("pattern").and_then(Value::as_str);
    let duration_ms = args
        .get("duration_ms")
        .and_then(Value::as_u64)
        .unwrap_or(1000);
    let max_events = args.get("max_events").and_then(Value::as_u64).unwrap_or(32);
    if !(1..=10_000).contains(&duration_ms) {
        return Err("duration_ms must be within 1..=10000".to_string());
    }
    if !(1..=1000).contains(&max_events) {
        return Err("max_events must be within 1..=1000".to_string());
    }
    Ok(json!({ "pattern": pattern, "duration_ms": duration_ms, "max_events": max_events }))
}

fn eval_params(args: &Value) -> Result<Value, String> {
    let code = required_str(args, "code")?;
    let module = args
        .get("module")
        .and_then(Value::as_str)
        .unwrap_or("console");
    Ok(json!({ "module": module, "code": code }))
}

fn eval_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "code": { "type": "string", "description": "Lua chunk evaluated inside the existing sandbox (same limits as modules)" },
            "module": { "type": "string", "description": "Lua environment/module name (default 'console')" }
        },
        "required": ["code"],
        "additionalProperties": false
    })
}

fn id_params(args: &Value) -> Result<Value, String> {
    Ok(json!({ "id": required_str(args, "id")? }))
}

fn module_params(args: &Value) -> Result<Value, String> {
    Ok(json!({ "module": required_str(args, "module")? }))
}

fn session_export_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "base": { "type": "string", "description": "Session base name (defaults to the active or latest session)" },
            "dest": { "type": "string", "description": "Destination file for the exported JSONL" }
        },
        "additionalProperties": false
    })
}

fn session_export_params(args: &Value) -> Result<Value, String> {
    Ok(json!({
        "base": args.get("base").and_then(Value::as_str),
        "dest": args.get("dest").and_then(Value::as_str),
    }))
}

fn search_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "pattern": { "type": "string", "description": "Event id prefix filter, e.g. net." },
            "limit": { "type": "integer", "minimum": 1, "maximum": 1000, "description": "Maximum matches (default 50)" }
        },
        "additionalProperties": false
    })
}

fn search_params(args: &Value) -> Result<Value, String> {
    let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(50);
    if !(1..=1000).contains(&limit) {
        return Err("limit must be within 1..=1000".to_string());
    }
    Ok(json!({
        "pattern": args.get("pattern").and_then(Value::as_str),
        "limit": limit,
    }))
}

fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "aika_status",
            description: "Runtime state, version and uptime",
            schema: empty_schema,
            method: "runtime.status",
            params: no_params,
        },
        Tool {
            name: "aika_diagnostics",
            description: "Lua memory, recent errors and recent log lines",
            schema: empty_schema,
            method: "diagnostics.snapshot",
            params: no_params,
        },
        Tool {
            name: "aika_events_catalog",
            description: "Registered event catalog with metrics",
            schema: empty_schema,
            method: "events.catalog",
            params: no_params,
        },
        Tool {
            name: "aika_events_tail",
            description: "Collect live events for a bounded window",
            schema: tail_schema,
            method: "events.tail",
            params: tail_params,
        },
        Tool {
            name: "aika_scripts_list",
            description: "Script modules known to the runtime",
            schema: empty_schema,
            method: "scripts.list",
            params: no_params,
        },
        Tool {
            name: "aika_scripts_reload",
            description: "Hot-reload one module (rollback on failure)",
            schema: || string_schema(&[("module", "Module id, e.g. client-monitor")]),
            method: "scripts.reload",
            params: module_params,
        },
        Tool {
            name: "aika_lua_eval",
            description: "Evaluate a Lua chunk inside the existing sandbox",
            schema: eval_schema,
            method: "lua.eval",
            params: eval_params,
        },
        Tool {
            name: "aika_modules_list",
            description: "Modules with state and dependencies",
            schema: empty_schema,
            method: "modules.list",
            params: no_params,
        },
        Tool {
            name: "aika_modules_enable",
            description: "Enable an authorized module",
            schema: || string_schema(&[("id", "Module id")]),
            method: "modules.enable",
            params: id_params,
        },
        Tool {
            name: "aika_modules_disable",
            description: "Disable a module",
            schema: || string_schema(&[("id", "Module id")]),
            method: "modules.disable",
            params: id_params,
        },
        Tool {
            name: "aika_observers_list",
            description: "Active observer subscriptions with metrics",
            schema: empty_schema,
            method: "observers.list",
            params: no_params,
        },
        Tool {
            name: "aika_render_stats",
            description:
                "Aggregated D3D9 Present metrics (count, failures, device lost, average duration)",
            schema: empty_schema,
            method: "render.stats",
            params: no_params,
        },
        Tool {
            name: "aika_input_stats",
            description: "Aggregated input/window/UI event counters",
            schema: empty_schema,
            method: "input.stats",
            params: no_params,
        },
        Tool {
            name: "aika_network_stats",
            description: "Aggregated network/http event counters",
            schema: empty_schema,
            method: "network.stats",
            params: no_params,
        },
        Tool {
            name: "aika_runtime_health",
            description: "Runtime health: status, Lua memory, bus metrics, errors, recording",
            schema: empty_schema,
            method: "runtime.health",
            params: no_params,
        },
        Tool {
            name: "aika_session_start",
            description: "Start recording the runtime session to JSONL",
            schema: empty_schema,
            method: "session.start",
            params: no_params,
        },
        Tool {
            name: "aika_session_stop",
            description: "Stop recording and write the session footer",
            schema: empty_schema,
            method: "session.stop",
            params: no_params,
        },
        Tool {
            name: "aika_session_export",
            description: "Export a recorded session (deduplicated JSONL)",
            schema: session_export_schema,
            method: "session.export",
            params: session_export_params,
        },
        Tool {
            name: "aika_events_search",
            description: "Search the recorded session for events by id prefix",
            schema: search_schema,
            method: "events.search",
            params: search_params,
        },
    ]
}

fn write_message(out: &mut impl Write, message: &Value) {
    let _ = writeln!(out, "{message}");
    let _ = out.flush();
}

fn respond(out: &mut impl Write, id: &Value, result: Value) {
    write_message(
        out,
        &json!({ "jsonrpc": "2.0", "id": id, "result": result }),
    );
}

fn respond_error(out: &mut impl Write, id: &Value, code: i64, message: &str) {
    write_message(
        out,
        &json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }),
    );
}

fn text_result(text: String, is_error: bool) -> Value {
    json!({ "content": [{ "type": "text", "text": text }], "isError": is_error })
}

fn handle_tools_call(link: &mut RuntimeLink, params: &Value) -> Value {
    let Some(name) = params.get("name").and_then(Value::as_str) else {
        return text_result("missing tool name".to_string(), true);
    };
    let Some(tool) = tools().into_iter().find(|t| t.name == name) else {
        return text_result(format!("unknown tool '{name}'"), true);
    };
    let args = params.get("arguments").cloned().unwrap_or(Value::Null);
    let call_params = match (tool.params)(&args) {
        Ok(value) => value,
        Err(message) => return text_result(format!("invalid arguments: {message}"), true),
    };
    match link.request(tool.method, call_params) {
        Ok(result) => text_result(
            serde_json::to_string_pretty(&result).unwrap_or_default(),
            false,
        ),
        Err(message) => text_result(message, true),
    }
}

fn main() -> std::process::ExitCode {
    let cli = Cli::parse();
    let mut link = RuntimeLink::new(cli.pid, Duration::from_millis(cli.timeout_ms));
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let message: Value = match serde_json::from_str(line) {
            Ok(message) => message,
            Err(err) => {
                respond_error(
                    &mut out,
                    &Value::Null,
                    rpc::PARSE_ERROR,
                    &format!("parse error: {err}"),
                );
                continue;
            }
        };
        let id = message.get("id").cloned();
        let method = message.get("method").and_then(Value::as_str).unwrap_or("");
        if id.is_none() {
            // Notification (e.g. notifications/initialized): no response.
            continue;
        }
        let id = id.unwrap_or(Value::Null);
        match method {
            "initialize" => respond(
                &mut out,
                &id,
                json!({
                    "protocolVersion": "2025-03-26",
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "aika-runtime-mcp", "version": env!("CARGO_PKG_VERSION") }
                }),
            ),
            "ping" => respond(&mut out, &id, json!({})),
            "tools/list" => {
                let list: Vec<Value> = tools()
                    .iter()
                    .map(|t| {
                        json!({
                            "name": t.name,
                            "description": t.description,
                            "inputSchema": (t.schema)()
                        })
                    })
                    .collect();
                respond(&mut out, &id, json!({ "tools": list }));
            }
            "tools/call" => {
                let params = message.get("params").cloned().unwrap_or(Value::Null);
                let result = handle_tools_call(&mut link, &params);
                respond(&mut out, &id, result);
            }
            other => respond_error(
                &mut out,
                &id,
                rpc::METHOD_NOT_FOUND,
                &format!("method not found: {other}"),
            ),
        }
    }
    std::process::ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_version_prints_package_version() {
        let err = Cli::try_parse_from(["aika-runtime-mcp", "--version"]).unwrap_err();
        assert_eq!(err.kind(), clap::error::ErrorKind::DisplayVersion);
        assert_eq!(
            err.to_string().trim(),
            format!("aika-runtime-mcp {}", env!("CARGO_PKG_VERSION"))
        );
    }

    #[test]
    fn tools_have_unique_names_and_valid_schemas() {
        let list = tools();
        let mut seen = std::collections::HashSet::new();
        for t in &list {
            assert!(seen.insert(t.name), "duplicate tool name: {}", t.name);
            let schema = (t.schema)();
            assert_eq!(schema["type"], "object");
        }
    }

    #[test]
    fn tail_and_search_params_validate_bounds() {
        assert!(tail_params(&json!({})).is_ok());
        assert!(tail_params(&json!({ "duration_ms": 0 })).is_err());
        assert!(tail_params(&json!({ "max_events": 1001 })).is_err());
        assert!(search_params(&json!({})).is_ok());
        assert!(search_params(&json!({ "limit": 0 })).is_err());
        assert!(search_params(&json!({ "limit": 1001 })).is_err());
    }

    #[test]
    fn handle_tools_call_rejects_missing_or_unknown_tool() {
        let mut link = RuntimeLink::new(None, Duration::from_millis(100));
        let res1 = handle_tools_call(&mut link, &json!({}));
        assert_eq!(res1["isError"], true);
        let res2 = handle_tools_call(&mut link, &json!({ "name": "no_such_tool" }));
        assert_eq!(res2["isError"], true);
    }
}
