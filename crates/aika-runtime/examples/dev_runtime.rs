//! Boots a runtime with IPC for local development of the host CLI.
//!
//! Usage: `cargo run -p aika-runtime --example dev_runtime`
//! Then, in another terminal:
//! `cargo run -p aika-runtime-host -- --pid <pid> status`

use aika_runtime::config::RuntimeConfig;
use aika_runtime::runtime::Runtime;
use std::time::Duration;

fn main() {
    let dir = std::env::temp_dir().join("aika-dev-runtime");
    std::fs::create_dir_all(&dir).expect("create data dir");
    let mut config = RuntimeConfig::default();
    config.instrumentation.tick = true;
    let runtime = Runtime::boot(dir, config).expect("runtime boots");
    println!("AIKA Runtime ready - pid={}", std::process::id());
    if let Some(ipc) = &runtime.ipc {
        println!("IPC pipe: {}", ipc.name());
    }
    println!("Ctrl+C to exit");
    loop {
        runtime.pump(Duration::from_millis(10));
        std::thread::sleep(Duration::from_millis(5));
    }
}
