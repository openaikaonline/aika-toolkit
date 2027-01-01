//! Property-based fuzz/bounds tests for all `aika-formats` binary parsers.
//!
//! Ensures arbitrary, truncated, or mutated byte slices never panic or trigger
//! arithmetic overflow in any parser.

use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn fuzz_jit_never_panics(data in prop::collection::vec(any::<u8>(), 0..512)) {
        let _ = aika_formats::jit::decode_jit(&data);
        // Also seed valid magics to exercise deeper parser branches.
        for magic in [b"JT31", b"JT41", b"JT33", b"JT35", b"JT20", b"JT30", b"JT3\0"] {
            let mut seeded = Vec::with_capacity(4 + data.len());
            seeded.extend_from_slice(magic);
            seeded.extend_from_slice(&data);
            let _ = aika_formats::jit::decode_jit(&seeded);
        }
    }

    #[test]
    fn fuzz_table_container_never_panics(data in prop::collection::vec(any::<u8>(), 0..512)) {
        use aika_formats::table::{ChecksumKind, CipherKind};
        let _ = aika_formats::table::unwrap_table_container(&data, 12, 464, CipherKind::BinKey1, ChecksumKind::Sum32, 0);
        let _ = aika_formats::table::unwrap_table_container(&data, 0, 72, CipherKind::BinKey1, ChecksumKind::Sum32, 0);
    }

    #[test]
    fn fuzz_ms3_and_msh_never_panic(data in prop::collection::vec(any::<u8>(), 0..512)) {
        let _ = aika_formats::ms3::parse_ms3(&data);
        let mut ms3_seeded = 2222u32.to_le_bytes().to_vec();
        ms3_seeded.extend_from_slice(&data);
        let _ = aika_formats::ms3::parse_ms3(&ms3_seeded);

        let _ = aika_formats::msh::parse_msh(&data);
        let mut msh_seeded = 2u32.to_le_bytes().to_vec();
        msh_seeded.extend_from_slice(&data);
        let _ = aika_formats::msh::parse_msh(&msh_seeded);
    }

    #[test]
    fn fuzz_bon_and_an2_never_panic(data in prop::collection::vec(any::<u8>(), 0..512)) {
        let _ = aika_formats::bon::parse_bon(&data);
        let _ = aika_formats::an2::parse_an2(&data);
        for ver in [2u32, 3u32] {
            let mut seeded = ver.to_le_bytes().to_vec();
            seeded.extend_from_slice(&data);
            let _ = aika_formats::an2::parse_an2(&seeded);
        }
        let _ = aika_formats::an2::parse_an2_chunk_summary(&data);
    }

    #[test]
    fn fuzz_map_parsers_never_panic(data in prop::collection::vec(any::<u8>(), 0..512)) {
        let _ = aika_formats::map::parse_hgt(&data);
        let _ = aika_formats::map::parse_att(&data);
        let _ = aika_formats::map::parse_clr(&data);
        let _ = aika_formats::map::parse_akm(&data);
        let _ = aika_formats::map::parse_zdat(&data);
        let _ = aika_formats::map::parse_nvi(&data);
        let mut nvi_seeded = 7777u32.to_le_bytes().to_vec();
        nvi_seeded.extend_from_slice(&data);
        let _ = aika_formats::map::parse_nvi(&nvi_seeded);
    }

    #[test]
    fn fuzz_effects_and_ui_never_panic(data in prop::collection::vec(any::<u8>(), 0..512)) {
        let _ = aika_formats::effects::parse_effect_mesh_list(&data);
        let _ = aika_formats::effects::parse_effect_texture_list(&data, "EffectTextureList.bin");
        let _ = aika_formats::effects::parse_mesh_effects(&data);
        let _ = aika_formats::effects::parse_bill_effects(&data);
        let _ = aika_formats::effects::parse_part_effects(&data);
        let _ = aika_formats::effects::parse_skill_effects(&data);
        let _ = aika_formats::ui::parse_ui_texture_list(&data);
        let _ = aika_formats::ui::parse_strdef(&data);
        let _ = aika_formats::ui::parse_colored_text_dat(&data);
        let _ = aika_formats::ui::parse_ypoint_dat(&data);
        let _ = aika_formats::ui::parse_ypoint_links_dat(&data);
        let _ = aika_formats::ui::parse_ui_scene_layout(&data);
    }

    #[test]
    fn mob_effects_preserve_nonempty_indices(
        data in prop::collection::vec(any::<u8>(), 4 * 52),
        tail in 1usize..52,
    ) {
        use aika_formats::effects::parse_mob_effects;
        prop_assert!(parse_mob_effects(&data[..data.len() - tail]).is_err());
        let rows = parse_mob_effects(&data).unwrap();
        let expected: Vec<_> = data.as_chunks::<52>().0.iter().enumerate()
            .filter_map(|(id, row)| row.iter().any(|&b| b != 0).then_some(id)).collect();
        prop_assert_eq!(rows.iter().map(|r| r.id).collect::<Vec<_>>(), expected);
        for r in rows {
            let start = 52 * r.id + 24;
            let ids = r.visual_effect_ids.map(i16::to_le_bytes);
            prop_assert_eq!(ids.as_flattened(), &data[start..start + 4]);
        }
    }

    #[test]
    fn contain_effects_never_panic(
        mut row in prop::collection::vec(any::<u8>(), aika_formats::effects::CONTAIN_EFFECT_RECORD),
        count in 0u8..=17,
    ) {
        row[13] = count;
        let result = aika_formats::effects::parse_contain_effects(&row);
        prop_assert_eq!(result.is_ok(), count <= 16);
    }
}
