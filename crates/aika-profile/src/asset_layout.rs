//! Resolution of Aika client assets in both supported on-disk layouts.
//!
//! The **Original** layout keeps assets in top-level folders (`Ani/`, `Mesh/`,
//! `Texture/`, `Effect/`, ...). The **Alternative** layout moves them under
//! `Assets/` and renames some folders (`Ani` -> `Animations`, `Texture` ->
//! `Textures`, ...). Tools resolve an Original folder or path to the Alternative
//! file when present and otherwise keep the Original location, so both layouts
//! work without copying or rewriting the client.

use std::path::{Path, PathBuf};

/// Original top-level folder -> Alternative folder under `Assets/`.
pub const ORIGINAL_ROOTS: &[(&str, &str)] = &[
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
    ORIGINAL_ROOTS
        .iter()
        .find(|(original, _)| name.eq_ignore_ascii_case(original))
        .map(|(_, target)| *target)
}

/// Returns `base/Assets` when that directory exists; otherwise `base` itself
/// (an Original-layout client root or a direct `Assets` directory supplied by
/// the user).
#[must_use]
pub fn asset_root(base: &Path) -> PathBuf {
    let alternative = base.join("Assets");
    if alternative.is_dir() {
        alternative
    } else {
        base.to_path_buf()
    }
}

/// Resolves an Original-layout top-level asset folder (`Ani`, `Texture`,
/// `Effect`, ...) to `Assets/<target>` when present, falling back to
/// `base/<original>`.
#[must_use]
pub fn dir(base: &Path, original: &str) -> PathBuf {
    let root = asset_root(base);
    if let Some(target) = target_for(original) {
        let alternative = root.join(target);
        if alternative.is_dir() {
            return alternative;
        }
    }
    base.join(original)
}

/// Resolves an Original-layout relative asset path (e.g. `Ani/BoneAniList.bin`
/// or `Effect/MeshEffects.bin`) to the Alternative path when it exists.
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
    fn resolves_original_and_alternative_dirs() {
        let base = temp("dirs");
        fs::create_dir_all(base.join("Assets").join("Animations")).unwrap();
        fs::create_dir_all(base.join("Ani")).unwrap();
        assert_eq!(dir(&base, "Ani"), base.join("Assets").join("Animations"));
        assert_eq!(dir(&base, "Texture"), base.join("Texture"));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn resolves_alternative_file_and_direct_assets_root() {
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
