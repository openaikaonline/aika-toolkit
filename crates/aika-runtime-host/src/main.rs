//! External developer console for the AIKA Runtime.
//!
//! All state lives in the runtime process; this CLI is a thin client over the
//! named-pipe protocol documented in `docs/runtime/IPC_PROTOCOL.md`.

use aika_runtime::ipc::{codes, PipeClient, Request, Response};
use clap::{Parser, Subcommand};
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Parser, Debug)]
#[command(name = "aika-runtime-host", version, about)]
struct Cli {
    /// Process id of the game running the runtime (defaults to AIKA_RUNTIME_PID).
    #[arg(long, global = true)]
    pid: Option<u32>,
    /// Connection timeout in milliseconds.
    #[arg(long, global = true, default_value = "3000")]
    timeout_ms: u64,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Runtime state, version and uptime.
    Status,
    /// Script modules known to the runtime.
    Scripts {
        #[command(subcommand)]
        command: ScriptsCommand,
    },
    /// Module management.
    Modules {
        #[command(subcommand)]
        command: ModulesCommand,
    },
    /// Event catalog and live tail.
    Events {
        #[command(subcommand)]
        command: EventsCommand,
    },
    /// Observe subscriptions.
    Observers,
    /// Memory, errors and recent logs.
    Diagnostics,
    /// Aggregated D3D9 Present metrics.
    Render,
    /// Aggregated input/window/UI event counts.
    Input,
    /// Aggregated network/http event counts.
    Network,
    /// Runtime health: status, memory, errors, backpressure, recording.
    Health,
    /// Continuously print events until interrupted (Ctrl+C).
    Monitor {
        /// Event id prefix filter, e.g. client.tick.
        #[arg(long)]
        pattern: Option<String>,
        /// Collection window per iteration in milliseconds.
        #[arg(long, default_value = "2000")]
        window_ms: u64,
    },
    /// Session recording.
    Session {
        #[command(subcommand)]
        command: SessionCommand,
    },
    /// Evaluate a Lua expression in the console environment.
    Eval {
        code: String,
        #[arg(long, default_value = "console")]
        module: String,
    },
    /// Interactive Lua console (one expression per line, `:quit` to exit).
    Console,
    /// Ask the runtime to shut down gracefully.
    Shutdown,
}

#[derive(Subcommand, Debug)]
enum SessionCommand {
    /// Start recording the runtime session to JSONL.
    Start,
    /// Stop recording and write the session footer.
    Stop,
    /// Export a session file (deduplicated, truncated lines skipped).
    Export {
        /// Session base name (defaults to the active or latest session).
        #[arg(long)]
        base: Option<String>,
        /// Destination file (defaults to <base>.export.jsonl next to the source).
        #[arg(long)]
        dest: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
enum ScriptsCommand {
    List,
    Reload { module: String },
}

#[derive(Subcommand, Debug)]
enum ModulesCommand {
    List,
    Enable { id: String },
    Disable { id: String },
}

#[derive(Subcommand, Debug)]
enum EventsCommand {
    Catalog,
    /// Published-event counters per id plus bus metrics.
    Stats,
    Tail {
        #[arg(long)]
        pattern: Option<String>,
        #[arg(long, default_value = "1000")]
        duration_ms: u64,
        #[arg(long, default_value = "32")]
        max_events: u64,
    },
}

fn resolve_pid(cli: &Cli) -> Result<u32, String> {
    cli.pid
        .or_else(|| {
            std::env::var("AIKA_RUNTIME_PID")
                .ok()
                .and_then(|v| v.parse().ok())
        })
        .ok_or_else(|| "no pid: pass --pid or set AIKA_RUNTIME_PID".to_string())
}

fn run(client: &mut PipeClient, method: &str, params: Value) -> Result<Response, String> {
    let request = Request {
        id: 1,
        method: method.to_string(),
        params,
    };
    client.request(&request).map_err(|e| e.to_string())
}

fn print_response(response: Response) -> i32 {
    if let Some(error) = response.error {
        eprintln!("error {}: {}", error.code, error.message);
        return 1;
    }
    if let Some(result) = response.result {
        println!(
            "{}",
            serde_json::to_string_pretty(&result).unwrap_or_default()
        );
    }
    0
}

fn main() -> std::process::ExitCode {
    let cli = Cli::parse();
    let pid = match resolve_pid(&cli) {
        Ok(pid) => pid,
        Err(message) => {
            eprintln!("{message}");
            return std::process::ExitCode::from(2);
        }
    };
    let mut client = match PipeClient::connect_to_pid(pid, Duration::from_millis(cli.timeout_ms)) {
        Ok(client) => client,
        Err(err) => {
            eprintln!("cannot connect to runtime of pid {pid}: {err}");
            return std::process::ExitCode::from(1);
        }
    };
    let hello = Request {
        id: 0,
        method: "runtime.hello".into(),
        params: json!({ "protocol_version": aika_runtime::ipc::PROTOCOL_VERSION }),
    };
    if let Err(err) = client.request(&hello) {
        eprintln!("handshake failed: {err}");
        return std::process::ExitCode::from(1);
    }

    let code = match &cli.command {
        Command::Status => run(&mut client, "runtime.status", Value::Null).map(print_response),
        Command::Scripts { command } => match command {
            ScriptsCommand::List => {
                run(&mut client, "scripts.list", Value::Null).map(print_response)
            }
            ScriptsCommand::Reload { module } => {
                run(&mut client, "scripts.reload", json!({ "module": module })).map(print_response)
            }
        },
        Command::Modules { command } => match command {
            ModulesCommand::List => {
                run(&mut client, "modules.list", Value::Null).map(print_response)
            }
            ModulesCommand::Enable { id } => {
                run(&mut client, "modules.enable", json!({ "id": id })).map(print_response)
            }
            ModulesCommand::Disable { id } => {
                run(&mut client, "modules.disable", json!({ "id": id })).map(print_response)
            }
        },
        Command::Events { command } => match command {
            EventsCommand::Catalog => {
                run(&mut client, "events.catalog", Value::Null).map(print_response)
            }
            EventsCommand::Stats => {
                run(&mut client, "events.stats", Value::Null).map(print_response)
            }
            EventsCommand::Tail {
                pattern,
                duration_ms,
                max_events,
            } => run(
                &mut client,
                "events.tail",
                json!({ "pattern": pattern, "duration_ms": duration_ms, "max_events": max_events }),
            )
            .map(print_response),
        },
        Command::Observers => run(&mut client, "observers.list", Value::Null).map(print_response),
        Command::Render => run(&mut client, "render.stats", Value::Null).map(print_response),
        Command::Input => run(&mut client, "input.stats", Value::Null).map(print_response),
        Command::Network => run(&mut client, "network.stats", Value::Null).map(print_response),
        Command::Health => run(&mut client, "runtime.health", Value::Null).map(print_response),
        Command::Monitor { pattern, window_ms } => {
            run_monitor(&mut client, pattern.clone(), *window_ms)
        }
        Command::Session { command } => match command {
            SessionCommand::Start => {
                run(&mut client, "session.start", Value::Null).map(print_response)
            }
            SessionCommand::Stop => {
                run(&mut client, "session.stop", Value::Null).map(print_response)
            }
            SessionCommand::Export { base, dest } => run(
                &mut client,
                "session.export",
                json!({ "base": base, "dest": dest }),
            )
            .map(print_response),
        },
        Command::Diagnostics => {
            run(&mut client, "diagnostics.snapshot", Value::Null).map(print_response)
        }
        Command::Eval { code, module } => run(
            &mut client,
            "lua.eval",
            json!({ "module": module, "code": code }),
        )
        .map(print_response),
        Command::Console => run_console(&mut client),
        Command::Shutdown => run(&mut client, "runtime.shutdown", Value::Null).map(print_response),
    };
    match code {
        Ok(code) => std::process::ExitCode::from(code as u8),
        Err(message) => {
            eprintln!("{message}");
            std::process::ExitCode::from(1)
        }
    }
}

/// Continuously tail events, printing each one as a compact JSON line on
/// stdout (diagnostics go to stderr). Runs until the process is interrupted.
fn run_monitor(
    client: &mut PipeClient,
    pattern: Option<String>,
    window_ms: u64,
) -> Result<i32, String> {
    eprintln!("monitor: streaming events (Ctrl+C to stop)");
    loop {
        let request = Request {
            id: 1,
            method: "events.tail".into(),
            params: json!({
                "pattern": pattern,
                "duration_ms": window_ms.clamp(200, 10000),
                "max_events": 256
            }),
        };
        match client.request(&request) {
            Ok(response) => {
                if let Some(error) = response.error {
                    eprintln!("monitor: {}: {}", error.code, error.message);
                } else if let Some(result) = response.result {
                    if let Some(events) = result.get("events").and_then(Value::as_array) {
                        for event in events {
                            println!("{}", serde_json::to_string(event).unwrap_or_default());
                        }
                    }
                }
            }
            Err(err) => eprintln!("monitor: {err} (retrying)"),
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn run_console(client: &mut PipeClient) -> Result<i32, String> {
    println!("AIKA Runtime console - Lua expressions, `:quit` to exit");
    let stdin = std::io::stdin();
    loop {
        eprint!("lua> ");
        let mut line = String::new();
        if stdin.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
            break;
        }
        let line = line.trim_end_matches(['\r', '\n']);
        if line == ":quit" || line == ":q" {
            break;
        }
        if line.trim().is_empty() {
            continue;
        }
        let response = run(
            client,
            "lua.eval",
            json!({ "module": "console", "code": line }),
        )?;
        if let Some(error) = response.error {
            if error.code == codes::INTERNAL {
                eprintln!("{}", error.message);
            } else {
                eprintln!("error {}: {}", error.code, error.message);
            }
        } else if let Some(result) = response.result {
            if let Some(output) = result.get("output").and_then(Value::as_str) {
                if !output.is_empty() {
                    println!("{output}");
                }
            }
        }
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_version_prints_package_version() {
        let err = Cli::try_parse_from(["aika-runtime-host", "--version"]).unwrap_err();
        assert_eq!(err.kind(), clap::error::ErrorKind::DisplayVersion);
        assert_eq!(
            err.to_string().trim(),
            format!("aika-runtime-host {}", env!("CARGO_PKG_VERSION"))
        );
    }

    #[test]
    fn parses_core_subcommands() {
        assert!(Cli::try_parse_from(["aika-runtime-host", "--pid", "1", "status"]).is_ok());
        assert!(Cli::try_parse_from(["aika-runtime-host", "--pid", "1", "health"]).is_ok());
        assert!(
            Cli::try_parse_from(["aika-runtime-host", "--pid", "1", "session", "export"]).is_ok()
        );
        assert!(
            Cli::try_parse_from(["aika-runtime-host", "--pid", "1", "events", "stats"]).is_ok()
        );
    }
}
