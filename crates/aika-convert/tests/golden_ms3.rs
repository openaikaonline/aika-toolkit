//! Golden SHA-256 verification tests for static `.MS3` -> `.glb` conversion (`M2`).
//!
//! - Standard `cargo test` runs synthetic `.MS3` -> `.glb` determinism and coordinate-system
//!   outward-normal verification without game assets.
//! - `cargo test --features real-assets` validates `tests/golden/ms3.sha256` against the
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
fn synthetic_ms3_to_glb_preserves_outward_normals_and_determinism() {
    use aika_convert::{
        convert_ms3_bytes_to_glb, ms3_to_static_ir, parse_ms3, ProfileRegistry, TextureResolver,
    };

    // Build a synthetic PosNormalUv triangle in D3D9 space where (p1 - p0) x (p2 - p0) == +n.
    let mut raw = Vec::new();
    for w in [2222u32, 0, 0, 0, 1, 1, 1, 1] {
        raw.extend_from_slice(&w.to_le_bytes());
    }
    let mut slot = [0u8; 50];
    slot[..10].copy_from_slice(b"missing.tg");
    raw.extend_from_slice(&slot);
    raw.extend_from_slice(&0u16.to_le_bytes());
    for w in [3u32, 3, 1, 0, 0, 0, 0, 0] {
        raw.extend_from_slice(&w.to_le_bytes());
    }
    // Triangle in XY plane at z=0 with normal +Z (raw RH cross of (1,0,0)x(0,1,0) = (0,0,+1)).
    for p in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
        for f in p {
            raw.extend_from_slice(&f.to_le_bytes());
        }
        for f in [0.0f32, 0.0, 1.0] {
            raw.extend_from_slice(&f.to_le_bytes());
        }
    }
    for uv in [[0.0f32, 0.0], [1.0, 0.0], [0.0, 1.0]] {
        raw.extend_from_slice(&uv[0].to_le_bytes());
        raw.extend_from_slice(&uv[1].to_le_bytes());
    }
    for idx in [0u16, 1, 2] {
        raw.extend_from_slice(&idx.to_le_bytes());
    }
    raw.extend_from_slice(&1u16.to_le_bytes());
    raw.extend_from_slice(&0u16.to_le_bytes());
    raw.extend_from_slice(&1u16.to_le_bytes());
    raw.extend_from_slice(&0u32.to_le_bytes());
    raw.extend_from_slice(&3u32.to_le_bytes());
    raw.extend_from_slice(&0u32.to_le_bytes());
    for f in [1.0f32, 0.0, 1.0, 0.0, 0.0, 0.0] {
        raw.extend_from_slice(&f.to_le_bytes());
    }

    let parsed = parse_ms3(&raw).expect("parse synthetic ms3");
    let (ir, resolved, unresolved) = ms3_to_static_ir(&parsed, "tri", &TextureResolver::empty());
    assert_eq!(resolved, 0);
    assert_eq!(unresolved, vec!["missing.tg"]);
    assert_eq!(ir.materials[0].base_color_factor, [0.5, 0.5, 0.5, 1.0]);

    // Verify RH cross product of converted triangle matches converted normal!
    let prim = &ir.primitives[0];
    let p0 = prim.positions[prim.indices[0] as usize];
    let p1 = prim.positions[prim.indices[1] as usize];
    let p2 = prim.positions[prim.indices[2] as usize];
    let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
    let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
    let cross = [
        e1[1] * e2[2] - e1[2] * e2[1],
        e1[2] * e2[0] - e1[0] * e2[2],
        e1[0] * e2[1] - e1[1] * e2[0],
    ];
    let n = prim.normals[prim.indices[0] as usize];
    let dot = cross[0] * n[0] + cross[1] * n[1] + cross[2] * n[2];
    assert!(
        dot > 0.99,
        "converted normal must agree with flipped winding (dot={dot})"
    );

    let reg = ProfileRegistry::load_builtins().expect("builtins");
    let prof = reg.get("header12_suffix6_sl304").expect("profile");
    let (glb1, _) =
        convert_ms3_bytes_to_glb(&raw, "tri.ms3", "tri", prof, &TextureResolver::empty())
            .expect("glb 1");
    let (glb2, _) =
        convert_ms3_bytes_to_glb(&raw, "tri.ms3", "tri", prof, &TextureResolver::empty())
            .expect("glb 2");
    assert_eq!(
        sha256_hex(glb1.as_deref().expect("glb1 bytes")),
        sha256_hex(glb2.as_deref().expect("glb2 bytes"))
    );
}

#[cfg(feature = "real-assets")]
#[test]
fn verify_golden_ms3_hashes_against_configured_client() {
    use aika_convert::{
        convert_ms3_bytes_to_glb, DetectionOutcome, ProfileRegistry, TextureResolver,
    };
    use aika_profile::resolve_client;
    use std::fs;
    use std::path::PathBuf;

    let resolved = match resolve_client(None, None, None) {
        Ok(r) if r.path.is_dir() => r,
        Ok(r) => {
            eprintln!(
                "skipping golden .MS3 test: configured client dir does not exist ({})",
                r.path.display()
            );
            return;
        }
        Err(_) => {
            eprintln!("skipping golden .MS3 test: set AIKA_CLIENT_DIR or create aika.toml to run");
            return;
        }
    };

    let reg = ProfileRegistry::load_with_extra_dir(resolved.extra_profiles_dir.as_deref())
        .expect("load profiles");
    let profile = match reg.detect(&resolved.path).expect("detect profile").outcome {
        DetectionOutcome::Matched(p) => *p,
        other => panic!("expected unique profile match for golden .MS3 test, got {other:?}"),
    };

    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf();
    let golden_file = workspace_root
        .join("tests")
        .join("golden")
        .join("ms3.sha256");
    let contents = fs::read_to_string(&golden_file).expect("read tests/golden/ms3.sha256");

    let update = std::env::var("AIKA_UPDATE_GOLDENS").is_ok();
    let tex_resolver = TextureResolver::from_client_dir(&resolved.path);
    let mut checked = 0usize;
    let mut updated_lines: Vec<String> = Vec::new();
    for line in contents.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            updated_lines.push(line.to_string());
            continue;
        }
        let cols: Vec<&str> = trimmed.splitn(3, "  ").collect();
        if cols.len() != 3 {
            updated_lines.push(line.to_string());
            continue;
        }
        let expected_hash = cols[0].trim();
        let prof_id = cols[1].trim();
        let rel_path = cols[2].trim();
        if prof_id != profile.id {
            updated_lines.push(line.to_string());
            continue;
        }
        let full_path = resolved.path.join(rel_path);
        assert!(
            full_path.is_file(),
            "golden .MS3 asset missing for profile {}: {}",
            profile.id,
            rel_path
        );
        let raw = fs::read(&full_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", full_path.display()));
        let stem = full_path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "mesh".into());
        let (maybe_glb, _rec) =
            convert_ms3_bytes_to_glb(&raw, rel_path, &stem, &profile, &tex_resolver)
                .unwrap_or_else(|e| panic!("failed to convert {rel_path}: {e}"));
        let glb = maybe_glb.unwrap_or_else(|| panic!("expected non-empty glb for {rel_path}"));
        let actual_hash = sha256_hex(&glb);
        if update {
            updated_lines.push(format!("{actual_hash}  {prof_id}  {rel_path}"));
        } else {
            assert_eq!(
                actual_hash, expected_hash,
                "golden .glb SHA-256 mismatch for {prof_id}/{rel_path}"
            );
        }
        checked += 1;
    }
    if update && checked > 0 {
        fs::write(&golden_file, format!("{}\n", updated_lines.join("\n"))).expect("write golden");
    }

    if checked == 0 {
        eprintln!(
            "skipping golden .MS3 test: no golden entries found for detected profile '{}'",
            profile.id
        );
    }
}
