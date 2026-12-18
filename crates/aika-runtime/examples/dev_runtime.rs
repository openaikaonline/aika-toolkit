//! Boots a runtime with IPC for local development of the host CLI.
//!
//! Usage:
//! `cargo run -p aika-runtime --example dev_runtime [-- <base-dir>]`
//!
//! Passing a client directory (e.g. the deployed AIKA client folder) makes the
//! runtime read its `aika-runtime.toml` and load the deployed `scripts/`
//! modules. Then, in another terminal:
//! `cargo run -p aika-runtime-host -- --pid <pid> status`

use aika_runtime::config::{RuntimeConfig, CONFIG_FILE_NAME};
use aika_runtime::runtime::Runtime;
use std::path::PathBuf;
use std::time::Duration;

fn main() {
    let dir: PathBuf = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("aika-dev-runtime"));
    std::fs::create_dir_all(&dir).expect("create data dir");
    let config = RuntimeConfig::load_or_default(&dir.join(CONFIG_FILE_NAME)).expect("config");
    let runtime = Runtime::boot(dir.clone(), config).expect("runtime boots");
    println!(
        "AIKA Runtime ready - pid={} base={}",
        std::process::id(),
        dir.display()
    );
    if let Some(ipc) = &runtime.ipc {
        println!("IPC pipe: {}", ipc.name());
    }
    println!("Ctrl+C to exit");
    loop {
        runtime.pump(Duration::from_millis(10));
        std::thread::sleep(Duration::from_millis(5));
    }
}
