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
    pub client: ClientSection,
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

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct ClientSection {
    pub enabled: bool,
    pub max_zoom: f32,
    pub scroll_speed: f32,
    pub creature_range: f32,
    pub creature_fade_band: f32,
    pub nameplate_range: f32,
    pub nameplate_player_range: f32,
    pub nameplate_far_range: f32,
    pub grass_object_range: u8,
    pub field_near: i32,
    pub field_far: i32,
    pub mesh_lod0: f32,
    pub mesh_lod1: f32,
    pub mesh_lod2: f32,
    pub shadow_fade_start: f32,
    pub shadow_fade_end: f32,
}

impl Default for ClientSection {
    fn default() -> Self {
        Self {
            enabled: false,
            max_zoom: 60.0,
            scroll_speed: 2.0,
            creature_range: 80.0,
            creature_fade_band: 4.0,
            nameplate_range: 80.0,
            nameplate_player_range: 100.0,
            nameplate_far_range: 125.0,
            grass_object_range: 88,
            field_near: 56,
            field_far: 200,
            mesh_lod0: 30.0,
            mesh_lod1: 60.0,
            mesh_lod2: 100.0,
            shadow_fade_start: 50.0,
            shadow_fade_end: 80.0,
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
        self.client.validate()?;
        Ok(())
    }
}

impl ClientSection {
    pub fn validate(&self) -> Result<(), ScriptError> {
        let check_f32 = |name: &str, v: f32, min: f32, max: f32| -> Result<(), ScriptError> {
            if !v.is_finite() || !(min..=max).contains(&v) {
                return Err(ScriptError::config(format!(
                    "client.{name} must be within {min}..={max}"
                )));
            }
            Ok(())
        };
        check_f32("max_zoom", self.max_zoom, 15.0, 150.0)?;
        check_f32("scroll_speed", self.scroll_speed, 0.5, 10.0)?;
        check_f32("creature_range", self.creature_range, 40.0, 200.0)?;
        check_f32("creature_fade_band", self.creature_fade_band, 1.0, 30.0)?;
        if self.creature_fade_band >= self.creature_range {
            return Err(ScriptError::config(
                "client.creature_fade_band must be < client.creature_range",
            ));
        }
        check_f32("nameplate_range", self.nameplate_range, 20.0, 200.0)?;
        check_f32(
            "nameplate_player_range",
            self.nameplate_player_range,
            30.0,
            250.0,
        )?;
        check_f32("nameplate_far_range", self.nameplate_far_range, 60.0, 300.0)?;
        if !(16..=120).contains(&self.grass_object_range) {
            return Err(ScriptError::config(
                "client.grass_object_range must be within 16..=120",
            ));
        }
        if !(14..=100).contains(&self.field_near) {
            return Err(ScriptError::config(
                "client.field_near must be within 14..=100",
            ));
        }
        if !(60..=400).contains(&self.field_far) {
            return Err(ScriptError::config(
                "client.field_far must be within 60..=400",
            ));
        }
        check_f32("mesh_lod0", self.mesh_lod0, 5.0, 100.0)?;
        check_f32("mesh_lod1", self.mesh_lod1, 10.0, 150.0)?;
        check_f32("mesh_lod2", self.mesh_lod2, 20.0, 250.0)?;
        if self.mesh_lod1 < self.mesh_lod0 || self.mesh_lod2 < self.mesh_lod1 {
            return Err(ScriptError::config(
                "client mesh_lod0 <= mesh_lod1 <= mesh_lod2 required",
            ));
        }
        check_f32("shadow_fade_start", self.shadow_fade_start, 10.0, 150.0)?;
        check_f32("shadow_fade_end", self.shadow_fade_end, 20.0, 200.0)?;
        if self.shadow_fade_end <= self.shadow_fade_start {
            return Err(ScriptError::config(
                "client.shadow_fade_end must be > client.shadow_fade_start",
            ));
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

    #[test]
    fn client_defaults_and_partial_override() {
        let def = RuntimeConfig::default();
        assert!(!def.client.enabled);
        assert_eq!(def.client.creature_range, 80.0);

        let cfg = RuntimeConfig::from_toml_str(
            r#"
[client]
enabled = true
creature_range = 95.0
"#,
        )
        .expect("valid client config");
        assert!(cfg.client.enabled);
        assert_eq!(cfg.client.creature_range, 95.0);
        assert_eq!(cfg.client.max_zoom, 60.0);
    }

    #[test]
    fn rejects_invalid_client_ranges() {
        for bad in [
            "[client]\ncreature_range = 10.0\n",
            "[client]\ngrass_object_range = 127\n",
            "[client]\nshadow_fade_start = 80.0\nshadow_fade_end = 50.0\n",
            "[client]\nmesh_lod0 = 60.0\nmesh_lod1 = 30.0\n",
        ] {
            let err = RuntimeConfig::from_toml_str(bad).unwrap_err();
            assert_eq!(err.kind, crate::error::ErrorKind::Config);
        }
    }
}
