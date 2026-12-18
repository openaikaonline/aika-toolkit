//! Module lifecycle: discovery, validation, ordered loading, enable/disable,
//! hot-reload with rollback and unload.
//!
//! Every module lives in its own directory with a `manifest.toml` and an entry
//! script. Observers and registry keys are owned by the module id, so unloading
//! a module can never leave callbacks pointing at freed memory.

use super::graph::ModuleGraph;
use super::manifest::ModuleManifest;
use crate::error::{ErrorKind, ScriptError};
use crate::logging::Logger;
use crate::lua::LuaHost;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModuleState {
    Discovered,
    Loaded,
    Enabled,
    Disabled,
    /// Reload failed but the previous known-good version is running.
    Degraded(String),
    Failed(String),
}

impl ModuleState {
    pub fn name(&self) -> &'static str {
        match self {
            ModuleState::Discovered => "discovered",
            ModuleState::Loaded => "loaded",
            ModuleState::Enabled => "enabled",
            ModuleState::Disabled => "disabled",
            ModuleState::Degraded(_) => "degraded",
            ModuleState::Failed(_) => "failed",
        }
    }
}

/// Public snapshot for IPC and the host UI.
#[derive(Debug, Clone)]
pub struct ModuleStatus {
    pub id: String,
    pub name: String,
    pub version: String,
    pub state: ModuleState,
    pub dependencies: Vec<String>,
    pub error: Option<String>,
}

#[derive(Debug)]
struct Entry {
    manifest: ModuleManifest,
    dir: PathBuf,
    state: ModuleState,
    error: Option<ScriptError>,
    /// Last source that loaded successfully, kept for rollback.
    last_good_source: Option<String>,
}

/// Coordinates Lua modules on top of a `LuaHost`.
pub struct ModuleManager {
    lua: Arc<LuaHost>,
    logger: Logger,
    root: PathBuf,
    modules: Mutex<BTreeMap<String, Entry>>,
}

impl std::fmt::Debug for ModuleManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModuleManager")
            .field("root", &self.root)
            .finish()
    }
}

impl ModuleManager {
    pub fn new(lua: Arc<LuaHost>, logger: Logger, root: impl Into<PathBuf>) -> Self {
        Self {
            lua,
            logger,
            root: root.into(),
            modules: Mutex::new(BTreeMap::new()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Entry>> {
        self.modules.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Scan the scripts root for module directories containing `manifest.toml`.
    pub fn discover(&self) -> Result<Vec<String>, ScriptError> {
        let mut found = Vec::new();
        let mut modules = self.lock();
        modules.clear();
        let entries = std::fs::read_dir(&self.root).map_err(|e| {
            ScriptError::new(
                ErrorKind::Io,
                format!("cannot read scripts root {}: {e}", self.root.display()),
            )
        })?;
        for entry in entries.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            let manifest_path = dir.join("manifest.toml");
            if !manifest_path.exists() {
                continue;
            }
            let manifest = ModuleManifest::load(&manifest_path)?;
            let id = manifest.id().to_string();
            found.push(id.clone());
            modules.insert(
                id,
                Entry {
                    manifest,
                    dir,
                    state: ModuleState::Discovered,
                    error: None,
                    last_good_source: None,
                },
            );
        }
        found.sort();
        Ok(found)
    }

    /// Validate every discovered manifest and the dependency graph.
    pub fn validate(&self) -> Result<Vec<String>, ScriptError> {
        let runtime_version = semver::Version::parse(crate::VERSION)
            .map_err(|e| ScriptError::internal(e.to_string()))?;
        let graph = {
            let modules = self.lock();
            let manifests: BTreeMap<String, ModuleManifest> = modules
                .iter()
                .map(|(id, entry)| (id.clone(), entry.manifest.clone()))
                .collect();
            for (id, manifest) in &manifests {
                let dir_name = modules[id]
                    .dir
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                manifest.validate(&runtime_version, &dir_name)?;
            }
            ModuleGraph.sort(&manifests)?
        };
        Ok(graph)
    }

    /// Load and enable every module in dependency order.
    ///
    /// A failing module never prevents the others from starting: failures are
    /// logged and the returned list contains only modules that reached the
    /// enabled state.
    pub fn start_all(&self) -> Result<Vec<String>, ScriptError> {
        let order = self.validate()?;
        let mut started = Vec::new();
        let mut failures = Vec::new();
        for id in order {
            let enabled = self
                .lock()
                .get(&id)
                .map(|e| e.manifest.module.enabled)
                .unwrap_or(false);
            if !enabled {
                continue;
            }
            match self.load(&id).and_then(|_| self.enable(&id)) {
                Ok(()) => started.push(id),
                Err(err) => {
                    self.logger
                        .error("modules", format!("module '{id}' failed to start: {err}"));
                    failures.push(format!("{id}: {err}"));
                }
            }
        }
        if !failures.is_empty() {
            self.logger.warn(
                "modules",
                format!(
                    "{} module(s) failed: {}",
                    failures.len(),
                    failures.join("; ")
                ),
            );
        }
        Ok(started)
    }

    fn entry_source(&self, id: &str) -> Result<(PathBuf, String), ScriptError> {
        let modules = self.lock();
        let entry = modules
            .get(id)
            .ok_or_else(|| ScriptError::new(ErrorKind::Module, format!("unknown module '{id}'")))?;
        let entry_path = entry.dir.join(&entry.manifest.module.entry);
        let source = std::fs::read_to_string(&entry_path).map_err(|e| {
            ScriptError::new(
                ErrorKind::Io,
                format!("cannot read {}: {e}", entry_path.display()),
            )
        })?;
        Ok((entry_path, source))
    }

    fn set_state(&self, id: &str, state: ModuleState, error: Option<ScriptError>) {
        if let Some(entry) = self.lock().get_mut(id) {
            entry.state = state;
            entry.error = error;
        }
    }

    fn load_source(&self, id: &str, entry_path: &Path, source: &str) -> Result<(), ScriptError> {
        let allowed = self
            .lock()
            .get(id)
            .and_then(|e| e.manifest.allowed_events());
        let entry_name = entry_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        self.lua
            .load_module_with_permissions(id, &entry_name, source, allowed)?;
        let _ = self.lua.call_module_function(id, "on_load")?;
        if let Some(entry) = self.lock().get_mut(id) {
            entry.last_good_source = Some(source.to_string());
        }
        self.apply_config(id);
        self.set_state(id, ModuleState::Loaded, None);
        Ok(())
    }

    /// Inject `config.json` (if present) into the module environment as `Config`.
    fn apply_config(&self, id: &str) {
        let Some(dir) = self.lock().get(id).map(|e| e.dir.clone()) else {
            return;
        };
        let config_path = dir.join("config.json");
        let Ok(text) = std::fs::read_to_string(&config_path) else {
            return;
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
            self.logger
                .warn("modules", format!("invalid config.json for '{id}'"));
            return;
        };
        let literal = json_to_lua_literal(&value);
        let chunk = format!("Config = {literal}");
        if let Err(err) = self.lua.eval_in_module(id, &chunk) {
            self.logger
                .warn("modules", format!("cannot apply config for '{id}': {err}"));
        }
    }

    /// Load a module (without enabling it).
    pub fn load(&self, id: &str) -> Result<(), ScriptError> {
        let (entry_path, source) = self.entry_source(id)?;
        match self.load_source(id, &entry_path, &source) {
            Ok(()) => Ok(()),
            Err(err) => {
                self.set_state(
                    id,
                    ModuleState::Failed(err.message.clone()),
                    Some(err.clone()),
                );
                Err(err)
            }
        }
    }

    /// Enable a loaded module (runs `on_enable`).
    pub fn enable(&self, id: &str) -> Result<(), ScriptError> {
        let state = self.lock().get(id).map(|e| e.state.clone());
        match state {
            Some(ModuleState::Loaded) | Some(ModuleState::Disabled) => {}
            Some(ModuleState::Enabled) => return Ok(()),
            other => {
                return Err(ScriptError::new(
                    ErrorKind::Module,
                    format!("module '{id}' cannot be enabled from state {other:?}"),
                ))
            }
        }
        match self.lua.call_module_function(id, "on_enable") {
            Ok(_) => {
                self.set_state(id, ModuleState::Enabled, None);
                Ok(())
            }
            Err(err) => {
                self.set_state(
                    id,
                    ModuleState::Failed(err.message.clone()),
                    Some(err.clone()),
                );
                Err(err)
            }
        }
    }

    /// Disable a module: runs `on_disable` and revokes every observer it owns.
    pub fn disable(&self, id: &str) -> Result<(), ScriptError> {
        let result = self.lua.call_module_function(id, "on_disable");
        self.lua_revoke(id);
        match result {
            Ok(_) => {
                self.set_state(id, ModuleState::Disabled, None);
                Ok(())
            }
            Err(err) => {
                self.set_state(
                    id,
                    ModuleState::Failed(err.message.clone()),
                    Some(err.clone()),
                );
                Err(err)
            }
        }
    }

    fn lua_revoke(&self, id: &str) {
        // The bus owns the subscriptions; Lua registry keys are reclaimed by
        // the host on unload. Revocation here stops callbacks immediately.
        self.lua.revoke_module_observers(id);
    }

    /// Reload a module from disk. On failure the last known-good source is
    /// restored and the module is marked `Degraded`.
    pub fn reload(&self, id: &str) -> Result<(), ScriptError> {
        let was_enabled = matches!(
            self.lock().get(id).map(|e| e.state.clone()),
            Some(ModuleState::Enabled)
        );
        let (entry_path, source) = self.entry_source(id)?;
        let _ = self.lua.call_module_function(id, "on_disable");
        match self.load_source(id, &entry_path, &source) {
            Ok(()) => {
                if was_enabled {
                    self.enable(id)?;
                }
                self.logger
                    .info("modules", format!("module '{id}' reloaded"));
                Ok(())
            }
            Err(err) => {
                let previous = self.lock().get(id).and_then(|e| e.last_good_source.clone());
                if let Some(previous) = previous {
                    if self.load_source(id, &entry_path, &previous).is_ok() {
                        if was_enabled {
                            let _ = self.enable(id);
                        }
                        self.set_state(
                            id,
                            ModuleState::Degraded(err.message.clone()),
                            Some(err.clone()),
                        );
                        self.logger.error(
                            "modules",
                            format!("reload of '{id}' failed; previous version restored: {err}"),
                        );
                        return Err(err);
                    }
                }
                self.set_state(
                    id,
                    ModuleState::Failed(err.message.clone()),
                    Some(err.clone()),
                );
                Err(err)
            }
        }
    }

    /// Unload a module completely.
    pub fn unload(&self, id: &str) -> bool {
        let _ = self.lua.call_module_function(id, "on_unload");
        let existed = self.lua.unload_module(id);
        if let Some(entry) = self.lock().get_mut(id) {
            entry.state = ModuleState::Discovered;
            entry.error = None;
            entry.last_good_source = None;
        }
        existed
    }

    pub fn statuses(&self) -> Vec<ModuleStatus> {
        self.lock()
            .iter()
            .map(|(id, entry)| ModuleStatus {
                id: id.clone(),
                name: entry.manifest.module.name.clone(),
                version: entry.manifest.module.version.clone(),
                state: entry.state.clone(),
                dependencies: entry.manifest.requires.keys().cloned().collect(),
                error: entry.error.as_ref().map(|e| e.to_string()),
            })
            .collect()
    }
}

/// Minimal JSON to Lua literal conversion for `config.json` injection.
pub fn json_to_lua_literal(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Null => "nil".to_string(),
        serde_json::Value::Bool(b) => b.to_string(),
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::String(s) => format!("{:?}", s),
        serde_json::Value::Array(items) => {
            let inner: Vec<String> = items.iter().map(json_to_lua_literal).collect();
            format!("{{ {} }}", inner.join(", "))
        }
        serde_json::Value::Object(map) => {
            let inner: Vec<String> = map
                .iter()
                .map(|(key, value)| format!("[{:?}] = {}", key, json_to_lua_literal(value)))
                .collect();
            format!("{{ {} }}", inner.join(", "))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{EventBus, EventClass, EventMeta, Stability};
    use crate::logging::Level;
    use crate::lua::LuaLimits;

    struct Fixture {
        root: PathBuf,
        manager: ModuleManager,
        bus: Arc<EventBus>,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn write_module(root: &Path, id: &str, manifest_extra: &str, init: &str) {
        let dir = root.join(id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("manifest.toml"),
            format!(
                "[module]\nid = \"{id}\"\nname = \"{id}\"\nversion = \"0.1.0\"\n{manifest_extra}"
            ),
        )
        .unwrap();
        std::fs::write(dir.join("init.lua"), init).unwrap();
    }

    fn fixture(init_a: &str) -> Fixture {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let unique = COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let root =
            std::env::temp_dir().join(format!("aika-modules-{}-{unique}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        write_module(&root, "mod-a", "", init_a);
        write_module(
            &root,
            "mod-b",
            "[requires]\nmod-a = \"^0.1\"\n",
            "local module = {}\nfunction module.on_enable()\n  Events.on(\"test.event\", function() end)\nend\nreturn module\n",
        );
        let bus = Arc::new(EventBus::new(Default::default()));
        bus.register_event(EventMeta::new(
            "test.event",
            EventClass::Reliable,
            Stability::Stable,
            "test",
        ))
        .unwrap();
        let logger = Logger::new(Level::Debug, 256);
        let lua = LuaHost::new(Arc::clone(&bus), logger.clone(), LuaLimits::default()).unwrap();
        let manager = ModuleManager::new(lua, logger, root.clone());
        Fixture { root, manager, bus }
    }

    const A_COUNTER: &str = r#"
local module = {}
function module.on_enable()
  Events.on("test.event", function() end)
end
return module
"#;

    #[test]
    fn discovers_and_orders_by_dependencies() {
        let fixture = fixture(A_COUNTER);
        let found = fixture.manager.discover().unwrap();
        assert_eq!(found, vec!["mod-a", "mod-b"]);
        let order = fixture.manager.validate().unwrap();
        assert_eq!(order, vec!["mod-a", "mod-b"]);
    }

    #[test]
    fn starts_all_modules_and_tracks_state() {
        let fixture = fixture(A_COUNTER);
        fixture.manager.discover().unwrap();
        let started = fixture.manager.start_all().unwrap();
        assert_eq!(started, vec!["mod-a", "mod-b"]);
        let statuses = fixture.manager.statuses();
        assert!(statuses.iter().all(|s| s.state == ModuleState::Enabled));
        // both modules subscribed once
        assert_eq!(fixture.bus.observers().len(), 2);
    }

    #[test]
    fn reload_failure_restores_previous_version() {
        let fixture = fixture(A_COUNTER);
        fixture.manager.discover().unwrap();
        fixture.manager.start_all().unwrap();
        // Break the module on disk.
        std::fs::write(
            fixture.root.join("mod-a").join("init.lua"),
            "error('broken')",
        )
        .unwrap();
        let err = fixture.manager.reload("mod-a").unwrap_err();
        assert!(err.message.contains("broken"), "{}", err.message);
        let status = fixture
            .manager
            .statuses()
            .into_iter()
            .find(|s| s.id == "mod-a")
            .unwrap();
        assert!(
            matches!(status.state, ModuleState::Degraded(_)),
            "{:?}",
            status.state
        );
        // The old version is running again: its observer is back.
        assert!(!fixture.bus.observers().is_empty());
    }

    #[test]
    fn reload_success_replaces_observer_without_duplication() {
        let fixture = fixture(A_COUNTER);
        fixture.manager.discover().unwrap();
        fixture.manager.start_all().unwrap();
        let before = fixture.bus.observers().len();
        fixture.manager.reload("mod-a").unwrap();
        assert_eq!(
            fixture.bus.observers().len(),
            before,
            "no duplicate observers"
        );
    }

    #[test]
    fn unload_revokes_everything() {
        let fixture = fixture(A_COUNTER);
        fixture.manager.discover().unwrap();
        fixture.manager.start_all().unwrap();
        fixture.manager.unload("mod-a");
        assert_eq!(fixture.bus.observers().len(), 1);
    }

    #[test]
    fn config_json_is_injected() {
        let fixture = fixture(A_COUNTER);
        std::fs::write(
            fixture.root.join("mod-a").join("config.json"),
            r#"{"speed": 2, "name": "fast", "flags": [true, false]}"#,
        )
        .unwrap();
        fixture.manager.discover().unwrap();
        fixture.manager.start_all().unwrap();
        let value = fixture
            .manager
            .lua
            .eval_in_module(
                "mod-a",
                "return Config.speed + (Config.flags[1] and 1 or 0)",
            )
            .unwrap();
        assert_eq!(value, "3");
    }

    #[test]
    fn json_literal_roundtrip() {
        let value: serde_json::Value =
            serde_json::from_str(r#"{"a": 1, "b": [true, null, "x"]}"#).unwrap();
        assert_eq!(
            json_to_lua_literal(&value),
            r#"{ ["a"] = 1, ["b"] = { true, nil, "x" } }"#
        );
    }
}
