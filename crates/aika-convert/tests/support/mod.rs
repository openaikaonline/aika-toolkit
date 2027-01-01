//! Shared helpers for the feature-gated real-assets integration tests.

#![allow(dead_code)]

use std::path::PathBuf;

/// Client directory supplied by `cargo test-real --client-dir <PATH>`.
///
/// The value arrives through a test-only environment variable set by the
/// `aika-xtask` wrapper; the toolkit binaries do not read it.
pub fn client_dir() -> Option<PathBuf> {
    std::env::var_os("AIKA_TEST_CLIENT_DIR")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
}

/// Whether the wrapper's `--update-goldens` flag rewrites golden files.
pub fn update_goldens() -> bool {
    std::env::var_os("AIKA_UPDATE_GOLDENS").is_some()
}
