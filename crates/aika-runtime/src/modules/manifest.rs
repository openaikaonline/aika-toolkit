//! `manifest.toml` parsing and validation.

use crate::error::ScriptError;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

/// Root document of a module manifest.
#[derive(Debug, Clone, Deserialize)]
pub struct ModuleManifest {
    pub module: ModuleSection,
    #[serde(default)]
    pub requires: BTreeMap<String, String>,
    #[serde(default)]
    pub permissions: PermissionsSection,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModuleSection {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default = "default_entry")]
    pub entry: String,
    /// semver requirement against the runtime version, e.g. `">=0.1, <0.2"`.
    #[serde(default)]
    pub runtime: Option<String>,
    #[serde(default)]
    pub order: i64,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_entry() -> String {
    "init.lua".to_string()
}

fn default_true() -> bool {
    true
}

/// Capability restrictions declared by the module.
///
/// `events = None` means "not declared" and keeps the historical behaviour
/// (all registered events allowed); an explicit list restricts the module.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct PermissionsSection {
    #[serde(default)]
    pub events: Option<Vec<String>>,
    #[serde(default)]
    pub capabilities: Vec<String>,
}

impl ModuleManifest {
    pub fn from_toml_str(text: &str) -> Result<Self, ScriptError> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        toml::from_str::<Self>(text)
            .map_err(|e| ScriptError::config(format!("invalid manifest: {e}")))
    }

    pub fn load(path: &Path) -> Result<Self, ScriptError> {
        let text = std::fs::read_to_string(path)?;
        Self::from_toml_str(&text)
    }

    pub fn id(&self) -> &str {
        &self.module.id
    }

    /// Structural validation against the containing directory and the
    /// running runtime version.
    pub fn validate(
        &self,
        runtime_version: &semver::Version,
        dir_name: &str,
    ) -> Result<(), ScriptError> {
        if self.module.id != dir_name {
            return Err(ScriptError::config(format!(
                "module id {:?} does not match directory name {:?}",
                self.module.id, dir_name
            )));
        }
        semver::Version::parse(&self.module.version)
            .map_err(|e| ScriptError::config(format!("invalid module version: {e}")))?;
        if let Some(requirement) = &self.module.runtime {
            let req = semver::VersionReq::parse(requirement)
                .map_err(|e| ScriptError::config(format!("invalid runtime requirement: {e}")))?;
            if !req.matches(runtime_version) {
                return Err(ScriptError::config(format!(
                    "module {} requires runtime {requirement}, running {runtime_version}",
                    self.module.id
                )));
            }
        }
        for (dep, requirement) in &self.requires {
            semver::VersionReq::parse(requirement)
                .map_err(|e| ScriptError::config(format!("invalid requirement for {dep}: {e}")))?;
        }
        Ok(())
    }

    pub fn allowed_events(&self) -> Option<std::collections::HashSet<String>> {
        self.permissions
            .events
            .as_ref()
            .map(|list| list.iter().cloned().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
[module]
id = "demo-mod"
name = "Demo"
version = "1.2.3"
runtime = ">=0.1, <0.2"
order = 5

[requires]
other = "^0.1"

[permissions]
events = ["client.tick"]
capabilities = ["log.write"]
"#;

    fn runtime_version() -> semver::Version {
        semver::Version::parse(crate::VERSION).unwrap()
    }

    #[test]
    fn parses_full_manifest() {
        let manifest = ModuleManifest::from_toml_str(SAMPLE).unwrap();
        assert_eq!(manifest.id(), "demo-mod");
        assert_eq!(manifest.module.order, 5);
        assert_eq!(manifest.requires.get("other").unwrap(), "^0.1");
        assert!(manifest.allowed_events().unwrap().contains("client.tick"));
        manifest.validate(&runtime_version(), "demo-mod").unwrap();
    }

    #[test]
    fn rejects_id_folder_mismatch() {
        let manifest = ModuleManifest::from_toml_str(SAMPLE).unwrap();
        assert!(manifest.validate(&runtime_version(), "other-dir").is_err());
    }

    #[test]
    fn rejects_incompatible_runtime() {
        let manifest = ModuleManifest::from_toml_str(SAMPLE).unwrap();
        let future = semver::Version::parse("9.0.0").unwrap();
        let err = manifest.validate(&future, "demo-mod").unwrap_err();
        assert!(err.message.contains("requires runtime"));
    }

    #[test]
    fn rejects_invalid_version() {
        let text = SAMPLE.replace("1.2.3", "not-a-version");
        let manifest = ModuleManifest::from_toml_str(&text).unwrap();
        assert!(manifest.validate(&runtime_version(), "demo-mod").is_err());
    }

    #[test]
    fn accepts_bom_prefixed_manifest() {
        let with_bom = format!("\u{feff}{SAMPLE}");
        assert!(ModuleManifest::from_toml_str(&with_bom).is_ok());
    }
}
