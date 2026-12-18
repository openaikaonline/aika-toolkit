//! In-process smoke test: constructing a runtime handle must set the state
//! machine, open a log file and keep the logger usable without the game.

use aika_runtime::bootstrap::RuntimeHandle;
use aika_runtime::config::RuntimeConfig;
use aika_runtime::state::RuntimeState;
use aika_runtime::Level;

#[test]
fn handle_boots_and_logs() {
    let dir = std::env::temp_dir().join(format!("aika-runtime-smoke-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let handle = RuntimeHandle::new(dir.clone(), RuntimeConfig::default()).expect("boot");
    assert_eq!(handle.state(), RuntimeState::Running);

    handle.logger.info("test", "hello runtime");
    let entries = handle.logger.recent(10);
    assert!(entries.iter().any(|e| e.message == "hello runtime"));
    assert!(handle.logger.enabled(Level::Info));

    let log_file = handle.logs_dir().join("aika-runtime.log");
    assert!(
        log_file.exists(),
        "log file should exist at {}",
        log_file.display()
    );
    let contents = std::fs::read_to_string(&log_file).unwrap();
    assert!(contents.contains("hello runtime"));

    handle.degrade("simulated failure");
    assert_eq!(handle.state().name(), "degraded");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn invalid_config_is_rejected_at_boot() {
    let mut config = RuntimeConfig::default();
    config.limits.lua_memory_mb = 0;
    let dir = std::env::temp_dir().join("aika-runtime-smoke-invalid");
    assert!(RuntimeHandle::new(dir, config).is_err());
}
