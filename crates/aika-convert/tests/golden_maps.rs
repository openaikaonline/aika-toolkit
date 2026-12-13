//! Golden SHA-256 verification tests for map sector `.glb` and JSON exports (`M5`).
//!
//! - Standard `cargo test` verifies synthetic terrain + instanced scene `.glb` generation,
//!   upward terrain normals, `.att` rendering, and deterministic output.
//! - `cargo test --features real-assets` validates `tests/golden/maps.sha256` against the
//!   configured client (`AIKA_CLIENT_DIR` or `aika.toml`) filtered by detected profile ID.

fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64) * 8;
    let mut padded = data.to_vec();
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        let delta = [a, b, c, d, e, f, g, hh];
        for i in 0..8 {
            h[i] = h[i].wrapping_add(delta[i]);
        }
    }

    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write;
        let _ = write!(&mut out, "{word:08x}");
    }
    out
}

#[test]
fn synthetic_terrain_and_instanced_scene_glb_are_deterministic_and_face_up() {
    use aika_convert::{
        build_terrain_primitive, d3d9_euler_to_gltf_quat, parse_akm, parse_att, parse_clr,
        render_att_rgba, write_scene_glb, AlphaModeIr, MaterialIr,
    };
    use aika_formats::map::{AKM_FILE_BYTES, SECTOR_U16_GRID_BYTES};
    use aika_ir::{SceneIr, SceneNodeIr};

    let mut akm_raw = vec![0u8; AKM_FILE_BYTES];
    akm_raw[0] = 3;
    akm_raw[1..4].copy_from_slice(b"z01");
    akm_raw[4] = 4;
    akm_raw[5] = 8;
    // Gentle slope in vertex_heights
    for z in 0..129usize {
        for x in 0..129usize {
            let h = ((x + z) as i16) * 2;
            let off = 163_846 + (z * 129 + x) * 2;
            akm_raw[off..off + 2].copy_from_slice(&h.to_le_bytes());
        }
    }
    let akm = parse_akm(&akm_raw).expect("akm");
    let clr_raw = [0x30u8, 0x84u8].repeat(SECTOR_U16_GRID_BYTES / 2);
    let clr = parse_clr(&clr_raw).expect("clr");

    let (prim, avg_ny) = build_terrain_primitive(Some(&akm), None, Some(&clr), 2, 0);
    assert!(
        avg_ny > 0.9,
        "terrain normals must point +Y up, got {avg_ny}"
    );
    assert_eq!(prim.positions.len(), 65 * 65);
    assert_eq!(prim.indices.len(), 64 * 64 * 6);

    let q = d3d9_euler_to_gltf_quat([1.57, 0.0, 0.0]);
    let qlen = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    assert!((qlen - 1.0).abs() < 1e-5);

    let scene = SceneIr {
        name: "synthetic_sector".into(),
        meshes: vec![("terrain".into(), vec![prim])],
        nodes: vec![
            SceneNodeIr {
                name: "terrain_0".into(),
                mesh_index: 0,
                translation: [0.0, 0.0, 0.0],
                rotation_xyzw: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0, 1.0, 1.0],
            },
            SceneNodeIr {
                name: "terrain_inst_1".into(),
                mesh_index: 0,
                translation: [10.0, 2.0, -5.0],
                rotation_xyzw: q,
                scale: [1.0, 1.0, 1.0],
            },
        ],
        materials: vec![MaterialIr {
            name: "mat0".into(),
            base_color_factor: [1.0, 1.0, 1.0, 1.0],
            base_color_texture: None,
            double_sided: false,
            alpha_mode: AlphaModeIr::Opaque,
            unresolved_texture: None,
        }],
        textures: Vec::new(),
    };

    let glb1 = write_scene_glb(&scene).expect("glb1");
    let glb2 = write_scene_glb(&scene).expect("glb2");
    assert_eq!(sha256_hex(&glb1), sha256_hex(&glb2));

    let att_raw = [0x01u8, 0x00u8].repeat(SECTOR_U16_GRID_BYTES / 2);
    let att = parse_att(&att_raw).expect("att");
    let (w, h, rgba) = render_att_rgba(&att);
    assert_eq!((w, h, rgba.len()), (256, 256, 256 * 256 * 4));
}

#[cfg(feature = "real-assets")]
#[test]
fn verify_golden_map_hashes_against_configured_client() {
    use aika_convert::{
        assemble_sector_scene, parse_sector_id, DetectionOutcome, ProfileRegistry,
        SectorExportOptions,
    };
    use aika_profile::resolve_client;
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::PathBuf;

    let resolved = match resolve_client(None, None, None) {
        Ok(r) if r.path.is_dir() => r,
        Ok(r) => {
            eprintln!(
                "skipping golden map test: configured client dir does not exist ({})",
                r.path.display()
            );
            return;
        }
        Err(_) => {
            eprintln!("skipping golden map test: set AIKA_CLIENT_DIR or create aika.toml to run");
            return;
        }
    };

    let reg = ProfileRegistry::load_with_extra_dir(resolved.extra_profiles_dir.as_deref())
        .expect("registry");
    let profile = match reg.detect(&resolved.path).expect("detect").outcome {
        DetectionOutcome::Matched(prof) => *prof,
        other => panic!("expected matched profile, got {other:?}"),
    };

    let golden_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("golden")
        .join("maps.sha256");
    let content = fs::read_to_string(&golden_path).expect("read tests/golden/maps.sha256");

    let mut by_sector: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for line in content.lines() {
        let s = line.trim();
        if s.is_empty() || s.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = s.split_whitespace().collect();
        if parts.len() >= 4 && parts[1] == profile.id {
            by_sector
                .entry(parts[2].to_string())
                .or_default()
                .push((parts[3].to_string(), parts[0].to_string()));
        }
    }

    if by_sector.is_empty() {
        eprintln!(
            "skipping golden map test: no golden entries registered for profile '{}'",
            profile.id
        );
        return;
    }

    let update = std::env::var("AIKA_UPDATE_GOLDENS").is_ok();
    let opts = SectorExportOptions::default();
    let mut verified = 0usize;
    let mut new_hashes: BTreeMap<(String, String), String> = BTreeMap::new();
    for (sec, checks) in &by_sector {
        let (sx, sy) = parse_sector_id(sec).expect("valid sector id");
        let bundle = assemble_sector_scene(&resolved.path, &profile, sx, sy, &opts)
            .unwrap_or_else(|e| panic!("assemble {sec} failed: {e}"));
        for (kind, expected_hash) in checks {
            let actual = match kind.as_str() {
                "glb" => sha256_hex(&bundle.glb_bytes),
                "objects_json" => {
                    let s = serde_json::to_string_pretty(&bundle.objects_json).expect("json");
                    sha256_hex(s.as_bytes())
                }
                "att_json" => {
                    let s = serde_json::to_string_pretty(
                        bundle.att_summary.as_ref().expect("att_summary"),
                    )
                    .expect("json");
                    sha256_hex(s.as_bytes())
                }
                other => panic!("unknown golden kind {other}"),
            };
            if update {
                new_hashes.insert((sec.clone(), kind.clone()), actual);
            } else {
                assert_eq!(
                    actual, *expected_hash,
                    "golden map SHA-256 mismatch for {}/{sec} ({kind})",
                    profile.id
                );
            }
            verified += 1;
        }
    }
    if update && verified > 0 {
        let mut out_lines = Vec::new();
        for line in content.lines() {
            let s = line.trim();
            let parts: Vec<&str> = s.split_whitespace().collect();
            if parts.len() >= 4 && parts[1] == profile.id {
                if let Some(h) = new_hashes.get(&(parts[2].to_string(), parts[3].to_string())) {
                    out_lines.push(format!("{h}  {}  {}  {}", parts[1], parts[2], parts[3]));
                    continue;
                }
            }
            out_lines.push(line.to_string());
        }
        fs::write(&golden_path, format!("{}\n", out_lines.join("\n"))).expect("write golden");
    }
    eprintln!(
        "verified {verified} golden map hashes across {} sectors for profile '{}'",
        by_sector.len(),
        profile.id
    );
}
