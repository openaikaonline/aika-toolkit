//! Resolution of Aika client assets in both supported on-disk layouts.
//!
//! Older clients keep assets in top-level folders (`Ani/`, `Mesh/`, `Texture/`,
//! `Effect/`, ...). The current distribution moves them under `Assets/` and
//! renames some folders (`Ani` -> `Animations`, `Texture` -> `Textures`, ...).
//! Tools resolve a legacy folder or path to the relocated file when present and
//! otherwise keep the legacy location, so both layouts work without copying or
//! rewriting the client.

use std::path::{Path, PathBuf};

/// Legacy top-level folder -> folder under `Assets/`.
pub const LEGACY_ROOTS: &[(&str, &str)] = &[
    ("Ani", "Animations"),
    ("bgm", "Music"),
    ("Effect", "Effects"),
    ("Env", "Environment"),
    ("Mesh", "Meshes"),
    ("Objects", "Objects"),
    ("Shader", "Shaders"),
    ("Sound", "Sounds"),
    ("Texture", "Textures"),
    ("UI", "UI"),
];

fn target_for(name: &str) -> Option<&'static str> {
    LEGACY_ROOTS
        .iter()
        .find(|(legacy, _)| name.eq_ignore_ascii_case(legacy))
        .map(|(_, target)| *target)
}

/// Returns `base/Assets` when that directory exists; otherwise `base` itself
/// (a legacy client root or a direct `Assets` directory supplied by the user).
#[must_use]
pub fn asset_root(base: &Path) -> PathBuf {
    let relocated = base.join("Assets");
    if relocated.is_dir() {
        relocated
    } else {
        base.to_path_buf()
    }
}

/// Resolves a legacy top-level asset folder (`Ani`, `Texture`, `Effect`, ...)
/// to `Assets/<target>` when present, falling back to `base/<legacy>`.
#[must_use]
pub fn dir(base: &Path, legacy: &str) -> PathBuf {
    let root = asset_root(base);
    if let Some(target) = target_for(legacy) {
        let relocated = root.join(target);
        if relocated.is_dir() {
            return relocated;
        }
    }
    base.join(legacy)
}

/// Resolves a legacy relative asset path (e.g. `Ani/BoneAniList.bin` or
/// `Effect/MeshEffects.bin`) to the relocated path when it exists.
#[must_use]
pub fn resolve(base: &Path, relative: &str) -> PathBuf {
    let normalized = relative.replace('\\', "/");
    let direct = base.join(&normalized);
    if direct.is_file() {
        return direct;
    }
    let root = asset_root(base);
    let mut parts = normalized.split('/');
    if let Some(first) = parts.next() {
        if let Some(target) = target_for(first) {
            let mut candidate = root.join(target);
            for part in parts {
                if !part.is_empty() {
                    candidate.push(part);
                }
            }
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    direct
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp(name: &str) -> PathBuf {
        let p =
            std::env::temp_dir().join(format!("aika-asset-layout-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn resolves_relocated_and_legacy_dirs() {
        let base = temp("dirs");
        fs::create_dir_all(base.join("Assets").join("Animations")).unwrap();
        fs::create_dir_all(base.join("Ani")).unwrap();
        assert_eq!(dir(&base, "Ani"), base.join("Assets").join("Animations"));
        assert_eq!(dir(&base, "Texture"), base.join("Texture"));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn resolves_relocated_file_and_direct_assets_root() {
        let base = temp("file");
        let anim = base.join("Assets").join("Animations");
        fs::create_dir_all(&anim).unwrap();
        fs::write(anim.join("BoneAniList.bin"), b"x").unwrap();
        assert_eq!(
            resolve(&base, "Ani/BoneAniList.bin"),
            anim.join("BoneAniList.bin")
        );
        // A direct `Assets` directory supplied as the client root.
        assert_eq!(
            resolve(anim.parent().unwrap(), "Ani/BoneAniList.bin"),
            anim.join("BoneAniList.bin")
        );
        let _ = fs::remove_dir_all(&base);
    }
}
