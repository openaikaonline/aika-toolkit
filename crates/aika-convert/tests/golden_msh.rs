//! Golden SHA-256 verification tests for `.bon` + `.msh` skinned character `.glb` exports (`M3`).
//!
//! - Standard `cargo test` runs synthetic bind-pose identity, deformation, and `.glb`
//!   determinism checks without game assets.
//! - `cargo test --features real-assets` validates `tests/golden/msh.sha256` against the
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
fn synthetic_skinned_glb_bind_pose_and_deformation_sanity() {
    use aika_convert::{
        assemble_skinned_character, evaluate_skinned_pose, measure_bind_pose_error,
        measure_edge_stretch_ratio, parse_bon, parse_msh, write_skinned_character_glb,
        SkinnedPartInput,
    };

    // Synthetic 2-bone hierarchy: root 0 -> child 1
    let mut bon_raw = Vec::new();
    for &(p, b) in &[(-1i32, 0i32), (0, 1)] {
        bon_raw.extend_from_slice(&p.to_le_bytes());
        bon_raw.extend_from_slice(&b.to_le_bytes());
    }
    let bon = parse_bon(&bon_raw).expect("bon");

    // Synthetic 2-influence FVF 0x1118 mesh with non-trivial bone translation (bone 1 at y=1.0)
    let mut msh_raw = Vec::new();
    for w in [2u32, 0, 2, 0x1118, 40, 2, 2, 3, 3] {
        msh_raw.extend_from_slice(&w.to_le_bytes());
    }
    let ibm0: [f32; 16] = [
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ];
    let ibm1: [f32; 16] = [
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, -1.0, 0.0, 1.0,
    ];
    for m in [ibm0, ibm1] {
        for f in m {
            msh_raw.extend_from_slice(&f.to_le_bytes());
        }
    }
    for bid in [0i32, 1] {
        msh_raw.extend_from_slice(&bid.to_le_bytes());
    }
    // 3 vertices forming a rigid triangle attached 100% to bone 1
    for p in [[0.0f32, 1.0, 0.0], [0.5, 1.0, 0.0], [0.0, 1.5, 0.0]] {
        for f in p {
            msh_raw.extend_from_slice(&f.to_le_bytes());
        }
        msh_raw.extend_from_slice(&0.0f32.to_le_bytes()); // w0=0, implicit w1=1.0
        msh_raw.extend_from_slice(&[0u8, 1, 0, 0]);
        for f in [0.0f32, 0.0, 1.0] {
            msh_raw.extend_from_slice(&f.to_le_bytes());
        }
        for f in [0.0f32, 0.0] {
            msh_raw.extend_from_slice(&f.to_le_bytes());
        }
    }
    for i in [0u16, 1, 2] {
        msh_raw.extend_from_slice(&i.to_le_bytes());
    }
    msh_raw.extend_from_slice(&0u16.to_le_bytes());

    let msh = parse_msh(&msh_raw).expect("msh");
    let ch = assemble_skinned_character(
        "unit_char",
        Some(&bon),
        &[SkinnedPartInput {
            name: "part0".into(),
            msh,
            texture_path: None,
        }],
    );

    let (max_err, _) = measure_bind_pose_error(&ch);
    assert!(max_err < 1e-5, "bind pose error too high: {max_err}");

    // Rotating bone 1 by 30 deg must rigidly rotate the triangle (stretch ratio == 1.0)
    let rest = evaluate_skinned_pose(&ch, &[]);
    let posed = evaluate_skinned_pose(&ch, &[(1, [0.0, 0.0, 1.0], 30.0f32.to_radians())]);
    let stretch = measure_edge_stretch_ratio(&rest, &posed);
    assert!(
        (stretch - 1.0).abs() < 1e-4,
        "rigid bone rotation should have stretch ~1.0, got {stretch}"
    );

    let glb1 = write_skinned_character_glb(&ch).expect("glb1");
    let glb2 = write_skinned_character_glb(&ch).expect("glb2");
    assert_eq!(sha256_hex(&glb1), sha256_hex(&glb2));
}

#[cfg(feature = "real-assets")]
#[test]
fn verify_golden_msh_hashes_against_configured_client() {
    use aika_convert::{
        assemble_skinned_character, load_character_from_target, measure_bind_pose_error,
        write_skinned_character_glb, DetectionOutcome, ProfileRegistry, TextureResolver,
    };
    use aika_profile::resolve_client;
    use std::fs;
    use std::path::PathBuf;

    let resolved = match resolve_client(None, None, None) {
        Ok(r) if r.path.is_dir() => r,
        Ok(r) => {
            eprintln!(
                "skipping golden .msh test: configured client dir does not exist ({})",
                r.path.display()
            );
            return;
        }
        Err(_) => {
            eprintln!("skipping golden .msh test: set AIKA_CLIENT_DIR or create aika.toml to run");
            return;
        }
    };

    let reg = ProfileRegistry::load_with_extra_dir(resolved.extra_profiles_dir.as_deref())
        .expect("load profiles");
    let profile = match reg.detect(&resolved.path).expect("detect profile").outcome {
        DetectionOutcome::Matched(p) => *p,
        other => panic!("expected unique profile match for golden .msh test, got {other:?}"),
    };

    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf();
    let golden_file = workspace_root
        .join("tests")
        .join("golden")
        .join("msh.sha256");
    let contents = fs::read_to_string(&golden_file).expect("read tests/golden/msh.sha256");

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
        let target = cols[2].trim();
        if prof_id != profile.id {
            updated_lines.push(line.to_string());
            continue;
        }
        let (name, bon, parts) =
            load_character_from_target(target, &resolved.path, &profile, &tex_resolver)
                .unwrap_or_else(|e| panic!("failed to load {target}: {e}"));
        let ch = assemble_skinned_character(&name, bon.as_ref(), &parts);
        let (bind_err, _) = measure_bind_pose_error(&ch);
        assert!(
            bind_err < 1e-2,
            "bind-pose error exceeded threshold for {prof_id}/{target}: {bind_err}"
        );
        let glb = write_skinned_character_glb(&ch)
            .unwrap_or_else(|e| panic!("failed to write glb for {target}: {e}"));
        let actual_hash = sha256_hex(&glb);
        if update {
            updated_lines.push(format!("{actual_hash}  {prof_id}  {target}"));
        } else {
            assert_eq!(
                actual_hash, expected_hash,
                "golden skinned .glb SHA-256 mismatch for {prof_id}/{target}"
            );
        }
        checked += 1;
    }
    if update && checked > 0 {
        fs::write(&golden_file, format!("{}\n", updated_lines.join("\n"))).expect("write golden");
    }

    if checked == 0 {
        eprintln!(
            "skipping golden .msh test: no golden entries found for detected profile '{}'",
            profile.id
        );
    }
}
