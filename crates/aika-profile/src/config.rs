//! Local user configuration (`aika.toml`) and client directory resolution.

use crate::ProfileError;
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// Environment variable pointing to a user's local game client directory.
pub const ENV_CLIENT_DIR: &str = "AIKA_CLIENT_DIR";

/// Default local configuration file name (gitignored; see `aika.example.toml`).
pub const CONFIG_FILE_NAME: &str = "aika.toml";

/// Single `[[client]]` entry in `aika.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct ConfiguredClient {
    /// Name used to select this configured client.
    pub name: String,
    /// Path to the client directory.
    pub path: PathBuf,
    /// Optional profile override for this client.
    #[serde(default)]
    pub profile: Option<String>,
}

/// Local user configuration loaded from `aika.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct ClientConfig {
    /// Name of the default configured client, if set.
    pub default_client: Option<String>,
    /// Optional output directory for generated files.
    #[serde(default)]
    pub output_dir: Option<PathBuf>,
    /// Optional directory containing additional profiles.
    #[serde(default)]
    pub extra_profiles_dir: Option<PathBuf>,
    /// Configured client entries.
    #[serde(default)]
    pub client: Vec<ConfiguredClient>,
}

impl ClientConfig {
    /// Loads a `ClientConfig` from a TOML file path.
    pub fn load(path: &Path) -> Result<Self, ProfileError> {
        let text = fs::read_to_string(path).map_err(|source| ProfileError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        toml::from_str(&text).map_err(|source| ProfileError::Toml {
            path: path.to_path_buf(),
            source: Box::new(source),
        })
    }

    /// Searches upward from `start_dir` for `aika.toml` and loads it if found.
    pub fn discover_from(start_dir: &Path) -> Result<Option<(PathBuf, Self)>, ProfileError> {
        let mut cur = Some(start_dir);
        while let Some(dir) = cur {
            let candidate = dir.join(CONFIG_FILE_NAME);
            if candidate.is_file() {
                return Ok(Some((candidate.clone(), Self::load(&candidate)?)));
            }
            cur = dir.parent();
        }
        Ok(None)
    }

    /// Selects a configured client entry by name, or falls back to `default_client` / first entry.
    pub fn select_client(
        &self,
        requested_name: Option<&str>,
        config_path: &Path,
    ) -> Result<&ConfiguredClient, ProfileError> {
        if let Some(name) = requested_name.or(self.default_client.as_deref()) {
            self.client.iter().find(|c| c.name == name).ok_or_else(|| {
                ProfileError::UnknownConfiguredClient {
                    name: name.to_string(),
                    path: config_path.to_path_buf(),
                }
            })
        } else {
            self.client.first().ok_or(ProfileError::MissingClientDir)
        }
    }
}

/// Resolved client path plus optional profile override / extra profiles dir from `aika.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedClient {
    /// Path to the client directory.
    pub path: PathBuf,
    /// Optional profile override associated with the resolved client.
    pub profile_hint: Option<String>,
    /// Optional directory containing additional profiles.
    pub extra_profiles_dir: Option<PathBuf>,
    /// Optional output directory for generated files.
    pub output_dir: Option<PathBuf>,
}

/// Resolves the client directory using the strict precedence order:
/// 1. `--client-dir <PATH>`
/// 2. `--client <NAME>` (looked up in `aika.toml`)
/// 3. `AIKA_CLIENT_DIR` environment variable
/// 4. `default_client` (or first `[[client]]`) in `aika.toml`
pub fn resolve_client(
    cli_dir: Option<&Path>,
    cli_client_name: Option<&str>,
    config_file: Option<&Path>,
) -> Result<ResolvedClient, ProfileError> {
    let loaded_cfg = match config_file {
        Some(p) => Some((p.to_path_buf(), ClientConfig::load(p)?)),
        None => env::current_dir()
            .ok()
            .and_then(|cwd| ClientConfig::discover_from(&cwd).transpose())
            .transpose()?,
    };
    let extra_profiles_dir = loaded_cfg
        .as_ref()
        .and_then(|(_, cfg)| cfg.extra_profiles_dir.clone());
    let output_dir = loaded_cfg
        .as_ref()
        .and_then(|(_, cfg)| cfg.output_dir.clone());

    if let Some(dir) = cli_dir {
        return Ok(ResolvedClient {
            path: dir.to_path_buf(),
            profile_hint: None,
            extra_profiles_dir,
            output_dir,
        });
    }

    if let Some(name) = cli_client_name {
        let (cfg_path, cfg) = loaded_cfg.as_ref().ok_or(ProfileError::MissingClientDir)?;
        let entry = cfg.select_client(Some(name), cfg_path)?;
        return Ok(ResolvedClient {
            path: entry.path.clone(),
            profile_hint: entry.profile.clone().filter(|p| p != "auto"),
            extra_profiles_dir,
            output_dir,
        });
    }

    if let Some(val) = env::var_os(ENV_CLIENT_DIR) {
        if !val.is_empty() {
            return Ok(ResolvedClient {
                path: PathBuf::from(val),
                profile_hint: None,
                extra_profiles_dir,
                output_dir,
            });
        }
    }

    if let Some((cfg_path, cfg)) = loaded_cfg.as_ref() {
        let entry = cfg.select_client(None, cfg_path)?;
        return Ok(ResolvedClient {
            path: entry.path.clone(),
            profile_hint: entry.profile.clone().filter(|p| p != "auto"),
            extra_profiles_dir,
            output_dir,
        });
    }

    Err(ProfileError::MissingClientDir)
}

/// Convenience wrapper returning just the resolved client path.
pub fn resolve_client_dir(
    cli_dir: Option<&Path>,
    config_file: Option<&Path>,
) -> Result<PathBuf, ProfileError> {
    resolve_client(cli_dir, None, config_file).map(|r| r.path)
}
