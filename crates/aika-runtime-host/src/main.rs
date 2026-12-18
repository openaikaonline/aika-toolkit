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
    /// Observer subscriptions.
    Observers,
    /// Memory, errors and recent logs.
    Diagnostics,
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
