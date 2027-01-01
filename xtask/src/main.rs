//! Repository automation tasks.

use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

/// Repository automation for aika-toolkit.
#[derive(Parser, Debug)]
#[command(name = "aika-xtask")]
struct Cli {
    /// Task to run.
    #[command(subcommand)]
    command: Task,
}

/// Tasks accepted by this executable.
#[derive(Subcommand, Debug)]
enum Task {
    /// Run the feature-gated real-assets golden tests with the given client directory.
    TestRealAssets {
        /// Path to the game client directory.
        #[arg(long)]
        client_dir: PathBuf,

        /// Rewrite golden hash files from the exported outputs.
        #[arg(long)]
        update_goldens: bool,

        /// Extra arguments forwarded to `cargo test`, after `--`.
        #[arg(last = true)]
        cargo_args: Vec<String>,
    },
}

fn main() -> ExitCode {
    match Cli::parse().command {
        Task::TestRealAssets {
            client_dir,
            update_goldens,
            cargo_args,
        } => test_real_assets(&client_dir, update_goldens, cargo_args),
    }
}

fn test_real_assets(client_dir: &Path, update_goldens: bool, cargo_args: Vec<String>) -> ExitCode {
    if !client_dir.is_dir() {
        eprintln!(
            "error: client directory does not exist: {}",
            client_dir.display()
        );
        return ExitCode::FAILURE;
    }
    let client_dir = match client_dir.canonicalize() {
        Ok(path) => path,
        Err(err) => {
            eprintln!(
                "error: failed to resolve client directory {}: {err}",
                client_dir.display()
            );
            return ExitCode::FAILURE;
        }
    };

    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut command = Command::new(cargo);
    command
        .arg("test")
        .arg("--workspace")
        .arg("--features")
        .arg("real-assets");
    command.args(&cargo_args);
    command.env("AIKA_TEST_CLIENT_DIR", &client_dir);
    if update_goldens {
        command.env("AIKA_UPDATE_GOLDENS", "1");
    } else {
        command.env_remove("AIKA_UPDATE_GOLDENS");
    }

    match command.status() {
        Ok(status) if status.success() => ExitCode::SUCCESS,
        Ok(status) => ExitCode::from(
            status
                .code()
                .and_then(|code| u8::try_from(code).ok())
                .unwrap_or(1),
        ),
        Err(err) => {
            eprintln!("error: failed to run `{command:?}`: {err}");
            ExitCode::FAILURE
        }
    }
}
