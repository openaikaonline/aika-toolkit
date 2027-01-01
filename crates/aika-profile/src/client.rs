//! Explicit client-directory selection.

use crate::ProfileError;
use std::path::{Path, PathBuf};

/// Resolved client directory for the current invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedClient {
    /// Path to the client directory.
    pub path: PathBuf,
}

/// Returns the client directory supplied on the command line.
///
/// There is no environment variable, configuration file, or implicit fallback:
/// when no directory is supplied, resolution fails.
pub fn resolve_client(cli_dir: Option<&Path>) -> Result<ResolvedClient, ProfileError> {
    match cli_dir {
        Some(dir) => Ok(ResolvedClient {
            path: dir.to_path_buf(),
        }),
        None => Err(ProfileError::MissingClientDir),
    }
}
