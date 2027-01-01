//! Deterministic `snake_case` naming, collision resolution, and export manifests.
//!
//! All user-visible names produced by `aika-toolkit` (output directories, filenames,
//! glTF scene/node/mesh/material/skin/animation/image/texture names, and profile
//! IDs) pass through [`to_snake_case`] so every export follows one uniform,
//! ASCII-safe, deterministic convention while preserving the original game name
//! in glTF `extras.source_name` and per-output `manifest.json`.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// One mapping entry in an export `manifest.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestEntry {
    /// Name or relative path supplied by the source asset.
    pub original_name: String,
    /// Unique name or relative path chosen for the export.
    pub exported_name: String,
    /// Category of the exported item.
    pub kind: String,
}

/// A deterministic naming collision resolved by appending `_2`, `_3`, ...
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NameCollision {
    /// Source name that produced the collision.
    pub original_name: String,
    /// Normalized name before the uniqueness suffix was added.
    pub base_name: String,
    /// Unique name assigned after resolving the collision.
    pub resolved_name: String,
    /// Category of the exported item.
    pub kind: String,
}

/// Per-output `manifest.json` payload mapping original names to exported names.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportManifest {
    /// Mappings from source names to exported names.
    pub entries: Vec<ManifestEntry>,
    /// Collisions encountered and resolved while registering names.
    pub collisions: Vec<NameCollision>,
}

/// Character class used by the name normalizer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CharKind {
    /// ASCII uppercase letter.
    Upper,
    /// ASCII lowercase letter.
    Lower,
    /// ASCII digit.
    Digit,
    /// Character treated as a separator.
    Sep,
}

fn classify(ch: char) -> CharKind {
    if ch.is_ascii_uppercase() {
        CharKind::Upper
    } else if ch.is_ascii_lowercase() {
        CharKind::Lower
    } else if ch.is_ascii_digit() {
        CharKind::Digit
    } else {
        CharKind::Sep
    }
}

/// Convert any identifier or asset name to canonical ASCII `snake_case`.
///
/// Rules:
/// 1. Word boundaries are split at:
///    - `lower -> Upper` (`camelCase` -> `camel_case`)
///    - `Upper -> Upper + lower` (acronym before word: `PCMark` -> `pc_mark`)
///    - `letter <-> digit` (`Selling02` -> `selling_02`, `2DIcon` -> `2_d_icon`)
/// 2. Any run of characters outside `[A-Za-z0-9]` (including non-ASCII) becomes
///    a single `_`.
/// 3. Leading/trailing underscores are trimmed, repeated underscores collapsed,
///    and all ASCII letters are lowercased.
/// 4. If the result would be empty, returns `"unnamed"`.
/// 5. Names starting with a digit keep their leading digit(s) (`01Sword` -> `01_sword`).
pub fn to_snake_case(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len() + 8);
    let mut prev_kind: Option<CharKind> = None;

    for i in 0..chars.len() {
        let ch = chars[i];
        let kind = classify(ch);
        if kind == CharKind::Sep {
            if !out.is_empty() && !out.ends_with('_') {
                out.push('_');
            }
            prev_kind = Some(CharKind::Sep);
            continue;
        }

        let next_kind = chars.get(i + 1).map(|&nc| classify(nc));
        let split = match prev_kind {
            None | Some(CharKind::Sep) => false,
            Some(CharKind::Lower) => matches!(kind, CharKind::Upper | CharKind::Digit),
            Some(CharKind::Digit) => matches!(kind, CharKind::Upper | CharKind::Lower),
            Some(CharKind::Upper) => match kind {
                CharKind::Digit => true,
                CharKind::Upper => next_kind == Some(CharKind::Lower),
                CharKind::Lower | CharKind::Sep => false,
            },
        };

        if split && !out.is_empty() && !out.ends_with('_') {
            out.push('_');
        }
        out.push(ch.to_ascii_lowercase());
        prev_kind = Some(kind);
    }

    while out.ends_with('_') {
        out.pop();
    }
    if out.is_empty() {
        "unnamed".to_string()
    } else {
        out
    }
}

/// Convert the stem of a filename (stripping the last extension if present) to `snake_case`.
pub fn to_snake_case_stem(filename: &str) -> String {
    let base = filename.rsplit(['/', '\\']).next().unwrap_or(filename);
    let stem = match base.rfind('.') {
        Some(dot) if dot > 0 => &base[..dot],
        _ => base,
    };
    to_snake_case(stem)
}

/// Convert a relative path's directory components and file stem to `snake_case`,
/// preserving a lowercase extension (or replacing it with `new_ext` if provided).
pub fn to_snake_case_rel_path(rel_path: &str, new_ext: Option<&str>) -> String {
    let parts: Vec<&str> = rel_path
        .split(['/', '\\'])
        .filter(|p| !p.is_empty() && *p != ".")
        .collect();
    if parts.is_empty() {
        return match new_ext {
            Some(ext) => format!(
                "unnamed.{}",
                ext.trim_start_matches('.').to_ascii_lowercase()
            ),
            None => "unnamed".to_string(),
        };
    }

    let mut out_parts = Vec::with_capacity(parts.len());
    for (idx, part) in parts.iter().enumerate() {
        if idx + 1 < parts.len() {
            out_parts.push(to_snake_case(part));
        } else {
            let (stem, orig_ext) = match part.rfind('.') {
                Some(dot) if dot > 0 => (&part[..dot], Some(&part[dot + 1..])),
                _ => (*part, None),
            };
            let snake_stem = to_snake_case(stem);
            let ext = new_ext
                .map(|e| e.trim_start_matches('.').to_ascii_lowercase())
                .or_else(|| orig_ext.map(|e| e.to_ascii_lowercase()));
            match ext {
                Some(e) if !e.is_empty() => out_parts.push(format!("{snake_stem}.{e}")),
                _ => out_parts.push(snake_stem),
            }
        }
    }
    out_parts.join("/")
}

/// Strict `snake_case`-only CLI name matcher.
///
/// Accepts only the canonical `snake_case` form of `candidate`'s stem (e.g.
/// `mesh_pc_mark_selling_02` for `MeshPCMarkSelling02.MS3`, `ch_01` for `CH01.bon`).
pub fn matches_snake_case(candidate: &str, query: &str) -> bool {
    let q = query.trim();
    if q.is_empty() {
        return false;
    }
    to_snake_case_stem(candidate) == q
}

/// Tracks exported names within a scope, deterministically resolving collisions
/// (`_2`, `_3`, ...) and building a `manifest.json` record.
#[derive(Debug, Default)]
pub struct NameRegistry {
    /// Names already claimed within this registry.
    used: HashSet<String>,
    /// Mappings accumulated for the output manifest.
    entries: Vec<ManifestEntry>,
    /// Collisions encountered during registration.
    collisions: Vec<NameCollision>,
}

impl NameRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a single identifier (e.g. a node/material/clip/table name).
    pub fn register(&mut self, original_name: &str, kind: &str) -> String {
        let base = to_snake_case(original_name);
        let resolved = self.claim_unique(&base, None, original_name, kind);
        self.entries.push(ManifestEntry {
            original_name: original_name.to_string(),
            exported_name: resolved.clone(),
            kind: kind.to_string(),
        });
        resolved
    }

    /// Register a relative path converted to `snake_case`, resolving any collision
    /// deterministically by appending `_2`, `_3`, ... before the file extension.
    pub fn register_path(
        &mut self,
        original_rel_path: &str,
        new_ext: Option<&str>,
        kind: &str,
    ) -> String {
        self.register_path_as(original_rel_path, original_rel_path, new_ext, kind)
    }

    /// Register a derived output name while keeping the original source path in the manifest.
    pub fn register_path_as(
        &mut self,
        original_rel_path: &str,
        output_rel_path: &str,
        new_ext: Option<&str>,
        kind: &str,
    ) -> String {
        let base_path = to_snake_case_rel_path(output_rel_path, new_ext);
        let (stem_path, ext) = match base_path.rfind('.') {
            Some(dot) if dot > base_path.rfind('/').unwrap_or(0) => {
                (&base_path[..dot], Some(&base_path[dot + 1..]))
            }
            _ => (base_path.as_str(), None),
        };
        let resolved = self.claim_unique(stem_path, ext, original_rel_path, kind);
        self.entries.push(ManifestEntry {
            original_name: original_rel_path.to_string(),
            exported_name: resolved.clone(),
            kind: kind.to_string(),
        });
        resolved
    }

    fn claim_unique(
        &mut self,
        base_without_ext: &str,
        ext: Option<&str>,
        original_name: &str,
        kind: &str,
    ) -> String {
        let candidate = match ext {
            Some(e) => format!("{base_without_ext}.{e}"),
            None => base_without_ext.to_string(),
        };
        if self.used.insert(candidate.clone()) {
            return candidate;
        }
        let mut suffix = 2usize;
        loop {
            let next = match ext {
                Some(e) => format!("{base_without_ext}_{suffix}.{e}"),
                None => format!("{base_without_ext}_{suffix}"),
            };
            if self.used.insert(next.clone()) {
                self.collisions.push(NameCollision {
                    original_name: original_name.to_string(),
                    base_name: candidate,
                    resolved_name: next.clone(),
                    kind: kind.to_string(),
                });
                return next;
            }
            suffix += 1;
        }
    }

    pub fn entries(&self) -> &[ManifestEntry] {
        &self.entries
    }

    pub fn collisions(&self) -> &[NameCollision] {
        &self.collisions
    }

    pub fn manifest(&self) -> ExportManifest {
        ExportManifest {
            entries: self.entries.clone(),
            collisions: self.collisions.clone(),
        }
    }

    pub fn into_manifest(self) -> ExportManifest {
        ExportManifest {
            entries: self.entries,
            collisions: self.collisions,
        }
    }
}

/// Folds common Latin/PT-BR diacritics into ASCII letters before `to_snake_case`.
pub fn fold_ascii_diacritics(input: &str) -> String {
    input
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'Á' | 'À' | 'Â' | 'Ã' | 'Ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'u',
            'ç' | 'Ç' => 'c',
            'ñ' | 'Ñ' => 'n',
            _ => c,
        })
        .collect()
}

/// Formats an asset filename as `<name_snake>.<code_snake>.<ext>` for alphabetical sorting,
/// falling back to `<code_snake>.<ext>` when no distinct display name is available.
pub fn format_named_asset(display_name: Option<&str>, code: &str, ext: &str) -> String {
    let code_snake = to_snake_case(code);
    let ext_clean = ext.trim_start_matches('.').to_ascii_lowercase();
    if let Some(raw_name) = display_name {
        let folded = fold_ascii_diacritics(raw_name);
        let name_snake = to_snake_case(&folded);
        if !name_snake.is_empty() && name_snake != "unnamed" && name_snake != code_snake {
            return format!("{name_snake}.{code_snake}.{ext_clean}");
        }
    }
    format!("{code_snake}.{ext_clean}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_real_asset_names_to_snake_case() {
        let cases = [
            ("MeshPCMarkSelling02", "mesh_pc_mark_selling_02"),
            ("CH01", "ch_01"),
            ("MT03", "mt_03"),
            ("PR01", "pr_01"),
            ("ItemList6", "item_list_6"),
            ("BoneAniList", "bone_ani_list"),
            ("MeshTextureList", "mesh_texture_list"),
            ("LODList", "lod_list"),
            ("S_DecalValhallaCircle", "s_decal_valhalla_circle"),
            ("UIWindow", "ui_window"),
            ("LoginScene0", "login_scene_0"),
            ("NaviMeshData", "navi_mesh_data"),
            ("z010101", "z_010101"),
            ("XMLParser2D", "xml_parser_2_d"),
            ("already_snake_case", "already_snake_case"),
            ("  --Foo___Bar--  ", "foo_bar"),
        ];
        for (input, expected) in cases {
            assert_eq!(to_snake_case(input), expected, "input = {input:?}");
        }
    }

    #[test]
    fn treats_non_ascii_as_separator_and_handles_empty_and_leading_digits() {
        assert_eq!(to_snake_case("foo—bar"), "foo_bar");
        assert_eq!(to_snake_case("café01"), "caf_01");
        assert_eq!(to_snake_case("日本語テスト"), "unnamed");
        assert_eq!(to_snake_case(""), "unnamed");
        assert_eq!(to_snake_case("___---..."), "unnamed");
        assert_eq!(to_snake_case("01Sword"), "01_sword");
        assert_eq!(to_snake_case("3DModel"), "3_d_model");
    }

    #[test]
    fn converts_relative_paths_and_resolves_collisions_deterministically() {
        assert_eq!(
            to_snake_case_rel_path("Effect\\MeshPCMarkSelling02.MS3", Some("glb")),
            "effect/mesh_pc_mark_selling_02.glb"
        );
        assert_eq!(
            to_snake_case_rel_path("UI/ItemIcons01.jit", Some("png")),
            "ui/item_icons_01.png"
        );

        let mut reg = NameRegistry::new();
        assert_eq!(reg.register("FooBar", "mesh"), "foo_bar");
        assert_eq!(reg.register("foo_bar", "mesh"), "foo_bar_2");
        assert_eq!(reg.register("FOO-BAR", "mesh"), "foo_bar_3");
        assert_eq!(reg.collisions().len(), 2);
        assert_eq!(reg.collisions()[0].resolved_name, "foo_bar_2");
        assert_eq!(reg.collisions()[1].resolved_name, "foo_bar_3");

        let mut preg = NameRegistry::new();
        assert_eq!(
            preg.register_path("Objects/kahlF0001.MS3", Some("glb"), "mesh"),
            "objects/kahl_f_0001.glb"
        );
        assert_eq!(
            preg.register_path("Objects/kahlF0001_.MS3", Some("glb"), "mesh"),
            "objects/kahl_f_0001_2.glb"
        );
        assert_eq!(preg.collisions().len(), 1);
    }

    #[test]
    fn cli_matcher_accepts_snake_case_only() {
        assert!(matches_snake_case(
            "MeshPCMarkSelling02.MS3",
            "mesh_pc_mark_selling_02"
        ));
        assert!(!matches_snake_case(
            "MeshPCMarkSelling02.MS3",
            "MeshPCMarkSelling02"
        ));
        assert!(matches_snake_case("CH01.bon", "ch_01"));
        assert!(!matches_snake_case("CH01.bon", "CH01"));
        assert!(!matches_snake_case("CH01.bon", "ch_02"));
    }

    #[test]
    fn named_asset_formats_alphabetical_snake_case() {
        assert_eq!(
            format_named_asset(Some("Guerreiro"), "CH01", "glb"),
            "guerreiro.ch_01.glb"
        );
        assert_eq!(
            format_named_asset(Some("Templária"), "CH02", "glb"),
            "templaria.ch_02.glb"
        );
        assert_eq!(
            format_named_asset(Some("Ruínas Cahill"), "z010708", "glb"),
            "ruinas_cahill.z_010708.glb"
        );
        assert_eq!(format_named_asset(None, "MT42", "glb"), "mt_42.glb");
    }
}
