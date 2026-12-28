//! Runtime configuration, loaded from `aika-runtime.toml` next to the DLL.

use crate::error::ScriptError;
use serde::Deserialize;
use std::path::Path;

/// File name looked up next to the runtime module.
pub const CONFIG_FILE_NAME: &str = "aika-runtime.toml";

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct RuntimeConfig {
    pub runtime: RuntimeSection,
    pub limits: LimitsSection,
    pub ipc: IpcSection,
    pub instrumentation: InstrumentationSection,
    pub logging: LoggingSection,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct RuntimeSection {
    /// `"degrade"` keeps the game running with a degraded runtime;
    /// `"disable"` unloads the runtime entirely on failure.
    pub fail_policy: String,
    /// Directory for logs and generated state, relative to the DLL directory.
    pub data_dir: String,
}

impl Default for RuntimeSection {
    fn default() -> Self {
        Self {
            fail_policy: "degrade".to_string(),
            data_dir: "aika-runtime-data".to_string(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct LimitsSection {
    pub lua_memory_mb: usize,
    pub instructions_per_callback: u64,
    pub frame_budget_ms: u64,
    pub callback_budget_ms: u64,
    pub event_queue_capacity: usize,
}

impl Default for LimitsSection {
    fn default() -> Self {
        Self {
            lua_memory_mb: 24,
            instructions_per_callback: 200_000,
            frame_budget_ms: 5,
            callback_budget_ms: 2,
            event_queue_capacity: 4096,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct IpcSection {
    /// `"auto"` derives `\\.\pipe\aika-runtime-<pid>`.
    pub pipe: String,
    pub max_message_bytes: usize,
    pub max_connections: u32,
}

impl Default for IpcSection {
    fn default() -> Self {
        Self {
            pipe: "auto".to_string(),
            max_message_bytes: 1024 * 1024,
            max_connections: 4,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct InstrumentationSection {
    pub lifecycle: bool,
    pub wndproc: bool,
    pub message: bool,
    pub wininet: bool,
    pub tick: bool,
    pub frame: bool,
    pub network: bool,
    /// Optional path to a user-supplied 512-byte wire-protocol key table.
    pub network_key_table: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct LoggingSection {
    pub level: String,
    pub ring_capacity: usize,
}

impl Default for LoggingSection {
    fn default() -> Self {
        Self {
            level: "info".to_string(),
            ring_capacity: 2048,
        }
    }
}

impl RuntimeConfig {
    /// Parse and validate a configuration document.
    pub fn from_toml_str(text: &str) -> Result<Self, ScriptError> {
        let config: RuntimeConfig = toml::from_str(text)
            .map_err(|e| ScriptError::config(format!("invalid {CONFIG_FILE_NAME}: {e}")))?;
        config.validate()?;
        Ok(config)
    }

    /// Load from `path`, falling back to defaults when the file is absent.
    pub fn load_or_default(path: &Path) -> Result<Self, ScriptError> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = std::fs::read_to_string(path)?;
        Self::from_toml_str(&text)
    }

    /// Enforce sane ranges so a bad config cannot brick the host process.
    pub fn validate(&self) -> Result<(), ScriptError> {
        let limits = &self.limits;
        if !(1..=256).contains(&limits.lua_memory_mb) {
            return Err(ScriptError::config(
                "limits.lua_memory_mb must be within 1..=256",
            ));
        }
        if !(1..=100).contains(&limits.frame_budget_ms) {
            return Err(ScriptError::config(
                "limits.frame_budget_ms must be within 1..=100",
            ));
        }
        if !(1..=100).contains(&limits.callback_budget_ms) {
            return Err(ScriptError::config(
                "limits.callback_budget_ms must be within 1..=100",
            ));
        }
        if !(16..=1_048_576).contains(&limits.event_queue_capacity) {
            return Err(ScriptError::config(
                "limits.event_queue_capacity must be within 16..=1048576",
            ));
        }
        if !(4096..=16 * 1024 * 1024).contains(&self.ipc.max_message_bytes) {
            return Err(ScriptError::config(
                "ipc.max_message_bytes must be within 4096..=16777216",
            ));
        }
        match self.runtime.fail_policy.as_str() {
            "degrade" | "disable" => {}
            other => {
                return Err(ScriptError::config(format!(
                    "runtime.fail_policy must be \"degrade\" or \"disable\", got {other:?}"
                )))
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid() {
        assert!(RuntimeConfig::default().validate().is_ok());
    }

    #[test]
    fn parses_partial_document() {
        let cfg = RuntimeConfig::from_toml_str(
            r#"
[limits]
lua_memory_mb = 16
frame_budget_ms = 4
"#,
        )
        .expect("valid config");
        assert_eq!(cfg.limits.lua_memory_mb, 16);
        assert_eq!(cfg.limits.frame_budget_ms, 4);
        // untouched fields keep defaults
        assert_eq!(cfg.limits.instructions_per_callback, 200_000);
        assert_eq!(cfg.runtime.fail_policy, "degrade");
    }

    #[test]
    fn rejects_out_of_range_values() {
        let err = RuntimeConfig::from_toml_str("[limits]\nlua_memory_mb = 0\n").unwrap_err();
        assert_eq!(err.kind, crate::error::ErrorKind::Config);
    }

    #[test]
    fn rejects_unknown_fail_policy() {
        let err =
            RuntimeConfig::from_toml_str("[runtime]\nfail_policy = \"explode\"\n").unwrap_err();
        assert!(err.message.contains("fail_policy"));
    }

    #[test]
    fn rejects_malformed_toml() {
        assert!(RuntimeConfig::from_toml_str("[limits").is_err());
    }
}
