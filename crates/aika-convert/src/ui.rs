//! UI asset conversion (`UI/*` -> PNG atlases, per-item icon crops, JSON layouts & strings)
//! plus Part 3 audio extraction (`aika-convert audio`).

use crate::maps::write_rgba_png;
use crate::tables::TableKind;
use crate::{write_manifest_json, ConvertError};
use aika_formats::jit::decode_jit;
use aika_formats::naming::{to_snake_case_stem, NameRegistry};
use aika_formats::table::parse_item_list;
use aika_formats::ui::{
    map_item_icon_id, parse_colored_text_dat_with_profile, parse_strdef_with_profile,
    parse_texture_set, parse_ui_scene_layout, parse_ui_texture_list, parse_ypoint_dat,
    parse_ypoint_links_dat, UiWidgetRecord, ITEM_ICON_SIZE,
};
use aika_profile::VersionProfile;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

/// Summary of exported UI assets and decoded strings.
#[derive(Debug, Clone, Serialize)]
pub struct UiExportReport {
    /// Number of icon atlas images exported.
    pub atlases_exported: usize,
    /// Number of item records inspected.
    pub items_total: usize,
    /// Number of item records with a nonzero icon identifier.
    pub items_with_icon_id: usize,
    /// Number of item icons resolved to an available atlas.
    pub items_icon_resolved: usize,
    /// Number of individual icon images written.
    pub icon_crops_written: usize,
    /// Number of string-table entries exported.
    pub strdef_entries: usize,
    /// Number of entries in the UI texture list.
    pub ui_textures_listed: usize,
    /// Number of UI DAT files exported.
    pub dat_files_exported: usize,
    /// Source scene filenames paired with their extracted widget counts.
    pub scene_layouts_exported: Vec<(String, usize)>,
    /// Counts of decoded strings by selected encoding.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub encoding_counts: BTreeMap<String, usize>,
}

/// Summary of extracted audio and inventoried shader files.
#[derive(Debug, Clone, Serialize)]
pub struct AudioExportReport {
    /// Number of sound files extracted as MP3.
    pub sound_mp3: usize,
    /// Number of sound files extracted as WAV.
    pub sound_wav: usize,
    /// Number of sound files skipped because their format was not recognized.
    pub sound_other_skipped: usize,
    /// Number of background music MP3 files exported.
    pub bgm_mp3: usize,
    /// Number of files inventoried in the shader directory.
    pub shader_bins_inventoried: usize,
}

/// Exports UI atlases (`ItemIcons*.jit`), per-item icon crops (up to `max_icon_crops`),
/// `strdef*.bin`, `UITextureList.bin`, `UI/*.dat`, `UI/*Scene*.bin` JSON layouts,
/// an 80-icon contact sheet PNG, and 3 rendered UI layout preview PNGs.
pub fn export_ui_assets(
    client_dir: &Path,
    profile: &VersionProfile,
    out_dir: &Path,
    max_icon_crops: usize,
) -> Result<UiExportReport, ConvertError> {
    fs::create_dir_all(out_dir).map_err(|source| ConvertError::Io {
        path: out_dir.to_path_buf(),
        source,
    })?;
    let ui_dir = aika_profile::asset_layout::dir(client_dir, "UI");

    let mut manifest = NameRegistry::new();

    // 1. Decode ItemIcons01..NN.jit atlases -> PNG and cache in memory for icon cropping.
    let mut atlases: HashMap<u32, (u32, u32, Vec<u8>)> = HashMap::new();
    let atlas_dir = out_dir.join("atlases");
    fs::create_dir_all(&atlas_dir).map_err(|source| ConvertError::Io {
        path: atlas_dir.clone(),
        source,
    })?;
    for n in 1u32..=20 {
        let orig = format!("ItemIcons{n:02}.jit");
        let p = ui_dir.join(&orig);
        if !p.is_file() {
            continue;
        }
        if let Ok(raw) = fs::read(&p) {
            if let Ok(dec) = decode_jit(&raw) {
                let snake_rel =
                    manifest.register_path(&format!("atlases/{orig}"), Some("png"), "ui_atlas");
                let dst = out_dir.join(&snake_rel);
                write_rgba_png(&dst, dec.header.width, dec.header.height, &dec.rgba)?;
                atlases.insert(n, (dec.header.width, dec.header.height, dec.rgba));
            }
        }
    }

    // 2. Map ItemList items -> icon crops & build 80-icon contact sheet (10x8).
    let mut items_total = 0usize;
    let mut items_with_icon_id = 0usize;
    let mut items_icon_resolved = 0usize;
    let mut icon_crops_written = 0usize;
    let mut sheet_tiles: Vec<Vec<u8>> = Vec::new();

    let il_path = aika_profile::asset_layout::resolve(
        client_dir,
        &TableKind::ItemList
            .resolve_path(client_dir, profile)
            .to_string_lossy(),
    );
    if let Ok(raw) = fs::read(&il_path) {
        let parsed_tbl = parse_item_list(&raw, profile).or_else(|err| {
            if matches!(
                err,
                aika_formats::table::TableError::ChecksumMismatch { .. }
            ) {
                eprintln!(
                    "warning: {} checksum mismatch; falling back to lenient decode",
                    il_path.display()
                );
                aika_formats::table::parse_item_list_with_policy(
                    &raw,
                    profile,
                    aika_formats::table::ChecksumPolicy::Warn,
                )
            } else {
                Err(err)
            }
        });
        if let Ok(tbl) = parsed_tbl {
            items_total = tbl.records.len();
            let icons_dir = out_dir.join("icons");
            fs::create_dir_all(&icons_dir).map_err(|source| ConvertError::Io {
                path: icons_dir.clone(),
                source,
            })?;
            for rec in &tbl.records {
                let icon_id = rec.icon_id as u32;
                if icon_id == 0 {
                    continue;
                }
                items_with_icon_id += 1;
                let Some((atlas_num, _col, _row, px_x, px_y)) = map_item_icon_id(icon_id) else {
                    continue;
                };
                let Some((aw, ah, rgba)) = atlases.get(&atlas_num) else {
                    continue;
                };
                if px_x + ITEM_ICON_SIZE > *aw || px_y + ITEM_ICON_SIZE > *ah {
                    continue;
                }
                items_icon_resolved += 1;

                if icon_crops_written < max_icon_crops || sheet_tiles.len() < 80 {
                    let mut crop = vec![0u8; (ITEM_ICON_SIZE * ITEM_ICON_SIZE * 4) as usize];
                    for y in 0..ITEM_ICON_SIZE {
                        let src_off = (((px_y + y) * aw + px_x) * 4) as usize;
                        let dst_off = (y * ITEM_ICON_SIZE * 4) as usize;
                        crop[dst_off..dst_off + (ITEM_ICON_SIZE * 4) as usize].copy_from_slice(
                            &rgba[src_off..src_off + (ITEM_ICON_SIZE * 4) as usize],
                        );
                    }
                    if icon_crops_written < max_icon_crops {
                        write_rgba_png(
                            &icons_dir.join(format!("item_{:05}.png", rec.id)),
                            ITEM_ICON_SIZE,
                            ITEM_ICON_SIZE,
                            &crop,
                        )?;
                        icon_crops_written += 1;
                    }
                    if sheet_tiles.len() < 80 {
                        sheet_tiles.push(crop);
                    }
                }
            }
        }
    }

    // Write 10x8 (80 icons) contact sheet PNG.
    if !sheet_tiles.is_empty() {
        let cols = 10usize;
        let rows = sheet_tiles.len().div_ceil(cols);
        let pad = 4usize;
        let sz = ITEM_ICON_SIZE as usize;
        let sw = cols * sz + (cols + 1) * pad;
        let sh = rows * sz + (rows + 1) * pad;
        let mut canvas = vec![0u8; sw * sh * 4];
        for p in canvas.as_chunks_mut::<4>().0 {
            p.copy_from_slice(&[24, 28, 36, 255]);
        }
        for (idx, tile) in sheet_tiles.iter().enumerate() {
            let r = idx / cols;
            let c = idx % cols;
            let x0 = pad + c * (sz + pad);
            let y0 = pad + r * (sz + pad);
            for y in 0..sz {
                let src = y * sz * 4;
                let dst = ((y0 + y) * sw + x0) * 4;
                canvas[dst..dst + sz * 4].copy_from_slice(&tile[src..src + sz * 4]);
            }
        }
        write_rgba_png(
            &out_dir.join("icons_contact_sheet_m6.png"),
            sw as u32,
            sh as u32,
            &canvas,
        )?;
    }

    // 3. Export strdef*.bin -> JSON (original text decoded per profile, no translation).
    let mut strdef_entries = 0usize;
    let mut encoding_counts: BTreeMap<String, usize> = BTreeMap::new();
    let enc = &profile.table_container.string_encoding;
    let fb = profile.table_container.string_encoding_fallback.as_deref();
    let suffix = &profile.table_container.filename_suffix;
    let preferred_strdef = format!("strdef{suffix}.bin");
    let mut strdef_candidates = Vec::new();
    if let Ok(rd) = fs::read_dir(&ui_dir) {
        for entry in rd.flatten() {
            let path = entry.path();
            let fname = path
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let lower = fname.to_ascii_lowercase();
            if !(lower.starts_with("strdef") && lower.ends_with(".bin")) {
                continue;
            }
            let suffix_rank = u8::from(fname != preferred_strdef);
            let variant_rank = u8::from(fname.contains('_'));
            let size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            strdef_candidates.push((suffix_rank * 2 + variant_rank, u64::MAX - size, path));
        }
    }
    strdef_candidates.sort();
    for (_, _, sp) in strdef_candidates {
        if sp.is_file() {
            if let Ok(raw) = fs::read(&sp) {
                if let Ok((entries, counts)) = parse_strdef_with_profile(&raw, enc, fb) {
                    strdef_entries = entries.len();
                    for (k, v) in counts {
                        *encoding_counts.entry(k).or_insert(0) += v;
                    }
                    let text = serde_json::to_string_pretty(&entries).unwrap_or_default();
                    fs::write(out_dir.join("strdef.json"), text).map_err(|source| {
                        ConvertError::Io {
                            path: out_dir.join("strdef.json"),
                            source,
                        }
                    })?;
                    break;
                }
            }
        }
    }

    // 4. Export UITextureList.bin -> JSON.
    let mut ui_textures: HashMap<i32, String> = HashMap::new();
    let utl_path = ui_dir.join("UITextureList.bin");
    if let Ok(raw) = fs::read(&utl_path) {
        if let Ok(entries) = parse_ui_texture_list(&raw) {
            for e in &entries {
                ui_textures.insert(e.id as i32, e.path.clone());
            }
            let text = serde_json::to_string_pretty(&entries).unwrap_or_default();
            fs::write(out_dir.join("ui_texture_list.json"), text).map_err(|source| {
                ConvertError::Io {
                    path: out_dir.join("ui_texture_list.json"),
                    source,
                }
            })?;
        }
    }

    // 4b. Export TextureSet.bin -> JSON (sprite frames for every UI texture set).
    let texture_set_path = ui_dir.join("TextureSet.bin");
    if let Ok(raw) = fs::read(&texture_set_path) {
        if let Ok(sets) = parse_texture_set(&raw) {
            let text = serde_json::to_string_pretty(&sets).unwrap_or_default();
            let dst = out_dir.join("texture_set.json");
            fs::write(&dst, text).map_err(|source| ConvertError::Io { path: dst, source })?;
            manifest.register_path("TextureSet.bin", Some("json"), "ui_texture_set");
        }
    }

    // 5. Export UI/*.dat (CharInfo*, Story, YPoint, YPointL) -> JSON.
    let mut dat_files_exported = 0usize;
    let dat_dir = out_dir.join("dat");
    fs::create_dir_all(&dat_dir).map_err(|source| ConvertError::Io {
        path: dat_dir.clone(),
        source,
    })?;
    if let Ok(rd) = fs::read_dir(&ui_dir) {
        let mut dat_paths: Vec<std::path::PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dat")))
            .collect();
        dat_paths.sort();
        for p in dat_paths {
            let stem = p
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let fname = p
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let Ok(raw) = fs::read(&p) else { continue };
            let json_text = if stem.eq_ignore_ascii_case("YPoint") {
                parse_ypoint_dat(&raw)
                    .ok()
                    .and_then(|v| serde_json::to_string_pretty(&v).ok())
            } else if stem.eq_ignore_ascii_case("YPointL") {
                parse_ypoint_links_dat(&raw)
                    .ok()
                    .and_then(|v| serde_json::to_string_pretty(&v).ok())
            } else {
                let (lines, counts) = parse_colored_text_dat_with_profile(&raw, enc, fb);
                for (k, v) in counts {
                    *encoding_counts.entry(k).or_insert(0) += v;
                }
                serde_json::to_string_pretty(&lines).ok()
            };
            if let Some(txt) = json_text {
                let snake_rel =
                    manifest.register_path(&format!("dat/{fname}"), Some("json"), "ui_dat");
                let dst = out_dir.join(&snake_rel);
                fs::write(&dst, txt).map_err(|source| ConvertError::Io { path: dst, source })?;
                dat_files_exported += 1;
            }
        }
    }

    // 6. Export and render every UI window layout (LoginScene, SelCharScene, FieldScene).
    //    Client builds ship several resolutions/variants, so discover them instead of
    //    assuming the table filename suffix matches the scene suffix.
    let mut scene_layouts_exported = Vec::new();
    let layout_prefixes = [
        ("layout_login", "LoginScene"),
        ("layout_selchar", "SelCharScene"),
        ("layout_field", "FieldScene"),
    ];
    for (out_stem, prefix) in layout_prefixes {
        let mut scene_paths: Vec<(String, std::path::PathBuf)> = Vec::new();
        if let Ok(rd) = fs::read_dir(&ui_dir) {
            for entry in rd.flatten() {
                let path = entry.path();
                let fname = path
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if fname.starts_with(prefix) && fname.to_ascii_lowercase().ends_with(".bin") {
                    scene_paths.push((fname, path));
                }
            }
        }
        scene_paths.sort_by(|a, b| {
            let sa = fs::metadata(&a.1).map(|m| m.len()).unwrap_or(0);
            let sb = fs::metadata(&b.1).map(|m| m.len()).unwrap_or(0);
            sb.cmp(&sa).then_with(|| a.0.cmp(&b.0))
        });
        for (idx, (cname, sp)) in scene_paths.iter().enumerate() {
            let Ok(raw) = fs::read(sp) else { continue };
            let widgets = parse_ui_scene_layout(&raw);
            let (json_name, png_name) = if idx == 0 {
                (format!("{out_stem}.json"), format!("{out_stem}.png"))
            } else {
                let stem = to_snake_case_stem(cname);
                (
                    format!("{out_stem}_{stem}.json"),
                    format!("{out_stem}_{stem}.png"),
                )
            };
            let jt = serde_json::to_string_pretty(&widgets).unwrap_or_default();
            fs::write(out_dir.join(&json_name), jt).map_err(|source| ConvertError::Io {
                path: out_dir.join(&json_name),
                source,
            })?;
            render_ui_layout_png(&widgets, &out_dir.join(&png_name))?;
            manifest.register_path(cname, Some("json"), "ui_layout");
            scene_layouts_exported.push((cname.clone(), widgets.len()));
        }
    }

    let _ = write_manifest_json(&manifest, out_dir);

    Ok(UiExportReport {
        atlases_exported: atlases.len(),
        items_total,
        items_with_icon_id,
        items_icon_resolved,
        icon_crops_written,
        strdef_entries,
        ui_textures_listed: ui_textures.len(),
        dat_files_exported,
        scene_layouts_exported,
        encoding_counts,
    })
}

/// Renders a 1024x768 wireframe + tinted rect preview of a parsed UI layout from JSON records.
fn render_ui_layout_png(widgets: &[UiWidgetRecord], out_path: &Path) -> Result<(), ConvertError> {
    let w = 1024usize;
    let h = 768usize;
    let mut rgba = vec![0u8; w * h * 4];
    for p in rgba.as_chunks_mut::<4>().0 {
        p.copy_from_slice(&[18, 22, 30, 255]);
    }

    let parent_pos: HashMap<i32, (i32, i32)> = widgets
        .iter()
        .filter(|wd| wd.parent_id == 0)
        .map(|wd| (wd.id, (wd.x, wd.y)))
        .collect();

    for wd in widgets.iter().take(400) {
        let (px, py) = parent_pos.get(&wd.parent_id).copied().unwrap_or((0, 0));
        let x0 = (wd.x + px).clamp(0, w as i32 - 1) as usize;
        let y0 = (wd.y + py).clamp(0, h as i32 - 1) as usize;
        let x1 = (wd.x + px + wd.width).clamp(0, w as i32) as usize;
        let y1 = (wd.y + py + wd.height).clamp(0, h as i32) as usize;
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        let (fill, border): ([u8; 3], [u8; 3]) = match wd.widget_type {
            1 => ([42, 60, 92], [110, 165, 235]),  // Panel
            4 => ([98, 66, 42], [235, 175, 95]),   // Button
            15 => ([38, 86, 62], [110, 220, 160]), // EditBox
            _ => ([64, 52, 82], [175, 145, 215]),  // Other widget
        };
        for y in y0..y1 {
            for x in x0..x1 {
                let is_border = y == y0 || y + 1 == y1 || x == x0 || x + 1 == x1;
                let idx = (y * w + x) * 4;
                if is_border {
                    rgba[idx] = border[0];
                    rgba[idx + 1] = border[1];
                    rgba[idx + 2] = border[2];
                } else {
                    rgba[idx] = ((rgba[idx] as u16 + fill[0] as u16) / 2) as u8;
                    rgba[idx + 1] = ((rgba[idx + 1] as u16 + fill[1] as u16) / 2) as u8;
                    rgba[idx + 2] = ((rgba[idx + 2] as u16 + fill[2] as u16) / 2) as u8;
                }
            }
        }
    }

    write_rgba_png(out_path, w as u32, h as u32, &rgba)
}

/// Part 3 (`aika-convert audio`): extracts/renames raw MP3/WAV files from `Sound/*.bin` and `BGM/*.mp3`
/// without transcoding, and inventories `Shader/*.bin`.
pub fn extract_audio_and_inventory(
    client_dir: &Path,
    out_dir: &Path,
    write_files: bool,
) -> Result<AudioExportReport, ConvertError> {
    let mut rep = AudioExportReport {
        sound_mp3: 0,
        sound_wav: 0,
        sound_other_skipped: 0,
        bgm_mp3: 0,
        shader_bins_inventoried: 0,
    };
    let snd_out = out_dir.join("sound");
    let bgm_out = out_dir.join("bgm");
    if write_files {
        fs::create_dir_all(&snd_out).map_err(|source| ConvertError::Io {
            path: snd_out.clone(),
            source,
        })?;
        fs::create_dir_all(&bgm_out).map_err(|source| ConvertError::Io {
            path: bgm_out.clone(),
            source,
        })?;
    }

    let mut manifest = NameRegistry::new();

    if let Ok(rd) = fs::read_dir(aika_profile::asset_layout::dir(client_dir, "Sound")) {
        let mut paths: Vec<std::path::PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file())
            .collect();
        paths.sort();
        for p in paths {
            let Ok(raw) = fs::read(&p) else { continue };
            let fname = p
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            if raw.len() >= 4 && &raw[0..4] == b"RIFF" {
                rep.sound_wav += 1;
                if write_files {
                    let snake_rel =
                        manifest.register_path(&format!("sound/{fname}"), Some("wav"), "audio");
                    let dst = out_dir.join(&snake_rel);
                    fs::write(&dst, &raw)
                        .map_err(|source| ConvertError::Io { path: dst, source })?;
                }
            } else if (raw.len() >= 3 && &raw[0..3] == b"ID3")
                || (raw.len() >= 2 && raw[0] == 0xFF && (raw[1] & 0xE0) == 0xE0)
            {
                rep.sound_mp3 += 1;
                if write_files {
                    let snake_rel =
                        manifest.register_path(&format!("sound/{fname}"), Some("mp3"), "audio");
                    let dst = out_dir.join(&snake_rel);
                    fs::write(&dst, &raw)
                        .map_err(|source| ConvertError::Io { path: dst, source })?;
                }
            } else {
                rep.sound_other_skipped += 1;
            }
        }
    }

    if let Ok(rd) = fs::read_dir(aika_profile::asset_layout::dir(client_dir, "BGM")) {
        let mut paths: Vec<std::path::PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp3")))
            .collect();
        paths.sort();
        for p in paths {
            rep.bgm_mp3 += 1;
            if write_files {
                if let Some(fname) = p.file_name() {
                    let fname_s = fname.to_string_lossy();
                    let snake_rel =
                        manifest.register_path(&format!("bgm/{fname_s}"), Some("mp3"), "audio");
                    let _ = fs::copy(&p, out_dir.join(&snake_rel));
                }
            }
        }
    }

    if write_files && !manifest.entries().is_empty() {
        let _ = write_manifest_json(&manifest, out_dir);
    }

    if let Ok(rd) = fs::read_dir(aika_profile::asset_layout::dir(client_dir, "Shader")) {
        for ent in rd.flatten() {
            if ent.path().is_file() {
                rep.shader_bins_inventoried += 1;
            }
        }
    }

    Ok(rep)
}
