# Field Audit — every struct and every Aika-sourced field

Audit date: 2027-01-01. This is a historical snapshot, not a current proof of complete field coverage. The later `MobEffectRecord` and subsequent documentation changes are not included in its counts or per-field verdicts.

Since that snapshot, the names `class_requirement`, `skin_index`, `tint_id`, `use_direction` (mesh effects), `sky_texture_id`, and `equipment_slot_mask` have been corrected in the Rust API. Table and effect JSON preserve the previous names as compatibility aliases where applicable. The historical tables below retain their original names and verdicts.
At the time of this audit, the workspace had **179 structs**: **91 format structs** that decode Aika client bytes (591 fields, including six private `Cursor` helper fields) and **88 derived structs** in the IR, profile and converters (519 fields, mostly tool configuration/output). The tables below list the structs in that snapshot. Each listed format field has a verdict; the derived structs are classified as mirrors of Aika data or as tool/config/output types.

## Verdicts

- **C** — confirmed: offset, width/type and stated meaning agree with the client parser/runtime, a shipped source template, the server reference definitions, or a real-data invariant.
- **FIX** — corrected in this audit (the field is now C).
- **W** — wrong or misleading name/type/semantic grouping. The offset and usually the width are real, but the current JSON name should not be relied on. Where a rename was not applied, the proposed correction is listed below; the code carries a warning in its doc comment and the format docs carry the corrected meaning.
- **U** — unproven: the bytes decode, but no client read/template/server reference could tie the label/meaning to an authoritative use.
- **N/A** — private parser helper, not a field of an Aika file.
Method: read the current Rust structs/parsers, the current-client decompile (`AIKA_3a75c968/AIKA.c`, with checks in the other four decompiled builds), the Delphi/C++ reference-server record definitions, the client's text-parser format strings/templates where shipped, and scans of the real `client-perf` asset tree (3,211 loose `.an2`, 12,186 `.jit`, 2,889 `.ms3`, 6,051 `.msh`, 174 sectors, all 12 table types). Real-asset golden hashes were not regenerated: the available client is a hybrid/`header12_suffix11_sl72` variant whose goldens are documented as awaiting an official refresh.

## Summary

| Area | Structs | Fields | C | FIX | W | U | N/A |
|---|---:|---:|---:|---:|---:|---:|---:|
| Binary tables (`table/parsers.rs`, `table/cipher.rs`) | 32 | 237 | 207 | 2 | 18 | 10 | 0 |
| Visual effects (`effects.rs`) | 14 | 132 | 97 | 12 | 8 | 15 | 0 |
| Animation and skeleton (`an2.rs`, `bon.rs`) | 9 | 41 | 40 | 1 | 0 | 0 | 0 |
| Meshes (`ms3.rs`, `msh.rs`) | 12 | 65 | 50 | 5 | 0 | 6 | 4 |
| Maps (`map.rs`) | 12 | 60 | 45 | 0 | 4 | 9 | 2 |
| Textures, UI, and BC7 (`jit.rs`, `ui.rs`, `bc7.rs`) | 12 | 56 | 44 | 2 | 0 | 10 | 0 |
| **Format total** | **91** | **591** | **483** | **22** | **30** | **50** | **6** |
| Derived structs (classified, not per-field Aika verdicts) | 88 | 519 | — | — | — | — | — |

## Corrections applied in this audit

- `SkillData`: read `last_stand` safely with `rd_u32_opt`; accept 672/684/716/720-byte records (the previous 716-byte record path panicked; 672-byte profiles were rejected). Added a synthetic test for 672/716-byte records.
- `ItemList`/`SkillData` docs and the item presentation pipeline: item `0x108` is the material-type index ("Tipo de Material"), `0x12E` is the client `SkinIndex`, `0x130..0x136`/`0x138..0x13E` are four equipment mesh/texture IDs, `0x144` is the `Conjunto` tint/appearance group (not the SetItem stat-set id), and `0x10C` is a full 32-bit use value (coupons store amounts). The JSON names were kept for compatibility and marked historical in the code/docs.
- Effect records: the four `offset_xyz: [f32; 3]` fields were actually `lifetime_ms`, `cycle_ms`, `texture_cycle_ms` (`u32` each) in `MeshEffectRecord`, `BillEffectRecord`, `DecalEffectRecord`, `TailEffectRecord`; the exporter now emits `timing_ms` directly and no bogus `offset_xyz`. The PartEffect active-key filter now includes rotation, cycle-radius and flip-loop channels (no longer drops rotation-only keys).
- `An2Chunk.bin`: slot header is 22,540 bytes, followed by optional scale stream, translation stream, a stored `rot_bytes` word (validated against `(trans_bytes/12)*16`) and the rotation stream. `An2File::key` now bounds-checks frame and bone. Header word `0x04` was renamed `total_node_count`.
- `.ms3`: diffuse color is the last field of both color vertex layouts (`pos_idx, u, v[, lu, lv], bgra`); added the client-supported FVF `0x152` variant (`pos_normal_color_uv`); placeholder detection now uses `normal_count == 0xFFFFFFFF` or the last texture group `declared_count == 0`; chunk type 0 is validated. `.msh` header word `0x08` was renamed `skeleton_slot`.
- `.jit`: a short TGA payload is padded with the first bytes of the literal 18-byte footer `TRUEVISION-XFILE.\0` (not zeroes). UI colored-text parsing now drops lines that the client ignores instead of inventing a white `FFFFFF` line.
- `.akm`/`.att`/`.zdat`: `is_walkable` now includes bits 6 (secondary) and 9 (runtime dynamic blocker); bit 9 is named `dynamic_blocked`; `ZoneConnectCell` accessors use the four 2-bit direction values; tile-ID 0 is documented as valid and the `>=4095` check as a texture-availability cutoff. Field names `pad_0x07`, `pad_0x08`, `env_id`, `color_flags`, `bgm_or_zone_id` remain historical and are documented as TTile texture/UV, sky texture, water texture IDs, and a u16 selector respectively.
- `formats.akm.version` in profiles is now `formats.akm.zone_tag_len` (always 3; not a format version); the MSH/AKM probe labels were corrected, and the unsupported `JT43` probe claim was removed.

## Wrong/misleading field names (W) and proposed corrections

Most are intentionally not renamed in this commit because the table JSON is consumed by the server item/skill presentation import; renaming those needs a coordinated server/runtime change. The doc comments and format docs already state the correct meaning.

| Area | Struct.field | Proposed correction |
|---|---|---|
| tables | `ItemRecord.class_mask` | `class_requirement` (server class+rank composite); the separate u32 at 0x14C is now `equipment_slot_mask` (CLI alias `class_bitmask`) |
| tables | `ItemRecord.mesh_id_equip` | `skin_index` (1-based client SkinIndex) |
| tables | `ItemRecord.mesh_id_variant` | `mesh_ids[0]` (first of four equipment mesh IDs) |
| tables | `ItemRecord.mesh_variants_extra` | `mesh_ids[1..4]` (remaining equipment mesh IDs) |
| tables | `ItemRecord.texture_variants_extra` | `texture_ids[1..4]` (remaining equipment texture IDs) |
| tables | `ItemRecord.set_id` | `tint_id: u8` (Conjunto/appearance tint; not the SetItem stat-set id) |
| tables | `BoneAniRecord.part_counts_preview` | clip count + per-animation header words, not per-part counts |
| tables | `BoneAniRecord.speed_override_0x4ac` | zero/nonzero action-timing flag; a numeric `ms_per_subframe` is unsupported |
| tables | `AniTableEntry.flag` | displacement/knockback scalar (not a loop flag) |
| tables | `SetItemRecord.bonus_proc_type` | raw `eff_slot[10]` + `unknown_2[8]`, not a proc enum |
| tables | `MapAttCell.bgm_or_zone_id` | `map_or_zone_id: u16` (client reads a u16) |
| tables | `SetitemEffectRecord.layer0_effect_ids` | mesh effect IDs (group is CSV Mesh) |
| tables | `SetitemEffectRecord.mesh_or_bill_effect_ids` | con effect IDs |
| tables | `SetitemEffectRecord.layer0_colors_argb` | mesh colors |
| tables | `SetitemEffectRecord.mesh_colors_argb` | con colors |
| tables | `SetitemEffectRecord.layer0_attach_bones` | mesh attachment/effect-type codes, not bone indices |
| tables | `SetitemEffectRecord.part_attach_bones` | Part attachment codes, not bone indices |
| tables | `SetitemEffectRecord.mesh_attach_bones` | con attachment codes, not bone indices |
| effects | `MeshEffectRecord.sub_tex_or_type` | `texture_count` (client template) |
| effects | `MeshEffectRecord.blend_mode` | `use_direction` (client template) |
| effects | `MeshEffectRecord.timing_0x14` | `visible_term` + unknown second u16 |
| effects | `MeshEffectRecord.render_type` | `bone_rotation` |
| effects | `MeshEffectRecord.extra_flags_0x20` | texture-coordinate x/y/z fields |
| effects | `MeshEffectRecord.anim_flags_0x24` | rotation_random_xyz, position_random_mode, area, height |
| effects | `ParticleEffectRecord.use_direction_extra` | `velocity_direction` + `auto_stretch` |
| effects | `SkillEffectRecord.raw_u32_head` | `lifetime_ms` + `next_index: i16`; tags start at 0x06 |
| maps | `AkmTileCell.pad_0x07` | `layer1_ttile_id` (0..39, client-clamped) |
| maps | `AkmTileCell.pad_0x08` | `layer1_ttile_uv_index` (0..97, client-clamped) |
| maps | `AkmEnvironmentFooter.env_id` | `sky_texture_id` (<0x800; 10000 disables) |
| maps | `ZDatObject.color_flags` | two u16 water texture IDs (used only by water meshes 0x1452/0x1453) |

## Unproven fields (U)

Layout/offset is confirmed in these cases; the semantic label or predicted value is not. Treat these names as tentative.

| Area | Struct.field |
|---|---|
| tables | `ItemRecord.use_flag_0x104` |
| tables | `SkillRecord.unknown_0xcc` |
| tables | `ValidIndexSkeleton.valid_indices` |
| tables | `MeshListEntry.object_type` |
| tables | `An2InfoRecord.trigger_params_preview` |
| tables | `SetItemRecord.bonus_chance` |
| tables | `RandItemRecord.quantities` |
| tables | `RandItemRecord.announce_flags` |
| tables | `MapAttCell.unk_f32_0x00` |
| tables | `MapAttCell.unk_f32_0x04` |
| effects | `BillEffectRecord.sub_tex_or_type` |
| effects | `BillEffectRecord.blend_mode` |
| effects | `BillEffectRecord.timing_0x10` |
| effects | `BillEffectRecord.render_type` |
| effects | `DecalEffectRecord.sub_tex_or_type` |
| effects | `DecalEffectRecord.blend_mode` |
| effects | `DecalEffectRecord.scale_param_0x0c` |
| effects | `DecalEffectRecord.timing_0x10` |
| effects | `DecalEffectRecord.render_type` |
| effects | `TailEffectRecord.sub_tex_or_type` |
| effects | `TailEffectRecord.blend_mode` |
| effects | `TailEffectRecord.timing_0x10` |
| effects | `ContainEffectChild.flags` |
| effects | `ContainEffectRecord.period_ms` |
| effects | `ContainEffectRecord.cycle_ms` |
| mesh | `Ms3Header.render_flag_0x04` |
| mesh | `Ms3Header.render_layer_0x08` |
| mesh | `Ms3Header.mesh_count` |
| mesh | `Ms3Chunk.normal_count` |
| mesh | `Ms3Chunk.empty_bbox` |
| mesh | `Ms3File.is_empty_placeholder` |
| maps | `HgtFile.header_version` |
| maps | `ClrFile.width` |
| maps | `ClrFile.height` |
| maps | `ClrFile.rgb565` |
| maps | `AkmTileCell.pad_0x03` |
| maps | `AkmTileCell.pad_0x09` |
| maps | `AkmEnvironmentFooter.extra_colors` |
| maps | `AkmEnvironmentFooter.tail_floats` |
| maps | `AkmFile.tail_floats` |
| jit-ui | `UiWidgetRecord.id` |
| jit-ui | `UiWidgetRecord.parent_id` |
| jit-ui | `UiWidgetRecord.texture_id` |
| jit-ui | `UiWidgetRecord.x` |
| jit-ui | `UiWidgetRecord.y` |
| jit-ui | `UiWidgetRecord.width` |
| jit-ui | `UiWidgetRecord.height` |
| jit-ui | `UiWidgetRecord.color` |
| jit-ui | `UiWidgetRecord.string_id` |
| jit-ui | `UiWidgetRecord.inline_text` |

## Per-area field inventory

### Binary tables (`table/parsers.rs`, `table/cipher.rs`)

#### `TableMeta` — crates/aika-formats/src/table/parsers.rs

| Field | Type | Status |
|---|---|---|
| `table` | `String` | C |
| `total_slots` | `usize` | C |
| `active_records` | `usize` | C |
| `record_size` | `usize` | C |
| `header_hex` | `String` | C |
| `checksum_hex` | `Option<String>` | C |
| `checksum_ok` | `bool` | C |
| `roundtrip_ok` | `bool` | C |
| `encoding_counts` | `BTreeMap<String, usize>` | C |

#### `ItemRecord` — crates/aika-formats/src/table/parsers.rs

| Field | Type | Status |
|---|---|---|
| `id` | `usize` | C |
| `name` | `String` | C |
| `name_alt` | `String` | C |
| `description` | `String` | C |
| `is_stackable` | `u16` | C |
| `item_type` | `u16` | C |
| `use_flag_0x104` | `u32` | U |
| `subtype_0x108` | `i32` | C |
| `use_effect` | `u16` | C |
| `effect_group_0x10c` | `u32` | C |
| `delay_use` | `u32` | C |
| `price_honor` | `u32` | C |
| `price_medal` | `u32` | C |
| `price_gold` | `u32` | C |
| `buy_price` | `u32` | C |
| `sell_price` | `u32` | C |
| `class_mask` | `u16` | W |
| `mesh_id_equip` | `u16` | W |
| `mesh_id_variant` | `u16` | W |
| `mesh_variants_extra` | `[u16; 3]` | W |
| `texture_id` | `u16` | C |
| `texture_variants_extra` | `[u16; 3]` | W |
| `icon_id` | `u16` | C |
| `max_stack` | `u16` | C |
| `set_id` | `u16` | W |
| `expires` | `bool` | C |
| `min_level` | `u16` | C |
| `duration` | `u32` | C |
| `atk_fis` | `u16` | C |
| `def_fis` | `u16` | C |
| `mag_atk` | `u16` | C |
| `def_mag` | `u16` | C |
| `hp` | `u16` | C |
| `mp` | `u16` | C |
| `rarity` | `u8` | C |
| `trade_type` | `u8` | C |
| `durability` | `u16` | C |
| `effects` | `[u16; 3]` | C |
| `effect_values` | `[u16; 3]` | C |
| `change` | `bool` | C |
| `reduction` | `bool` | C |
| `fortification` | `bool` | C |
| `rank` | `u8` | C |
| `max_level` | `u16` | C |
| `type_price_item` | `u16` | C |
| `type_price_item_value` | `u16` | C |
| `can_sealed` | `u16` | C |

#### `ItemListTable` — crates/aika-formats/src/table/parsers.rs

| Field | Type | Status |
|---|---|---|
| `meta` | `TableMeta` | C |
| `records` | `Vec<ItemRecord>` | C |

#### `SkillRecord` — crates/aika-formats/src/table/parsers.rs

| Field | Type | Status |
|---|---|---|
| `id` | `usize` | C |
| `buff_group` | `u32` | C |
| `required_level` | `u32` | C |
| `max_level` | `u32` | C |
| `level` | `u32` | C |
| `skill_group_0x10` | `u32` | C |
| `name` | `String` | C |
| `name_alt` | `String` | C |
| `learn_skill_point` | `i32` | C |
| `learn_price` | `i32` | C |
| `class_id` | `i32` | C |
| `item_id` | `u32` | C |
| `item_value` | `u32` | C |
| `skill_mode` | `u32` | C |
| `mp_cost` | `i32` | C |
| `facion_cost` | `u32` | C |
| `pre_cooldown` | `u32` | C |
| `cooldown_ms` | `i32` | C |
| `cooldown_type` | `u32` | C |
| `target_type` | `u32` | C |
| `unique_type` | `u32` | C |
| `max_targets` | `u32` | C |
| `unknown_0xcc` | `u32` | U |
| `range` | `u32` | C |
| `damage_range` | `u32` | C |
| `success_rate` | `u32` | C |
| `aggressive` | `u32` | C |
| `buff_debuff` | `u32` | C |
| `attribute` | `i32` | C |
| `condition_effect_id` | `u32` | C |
| `damage` | `u32` | C |
| `additional_damage` | `u32` | C |
| `effect_ids` | `[i32; 4]` | C |
| `effect_values` | `[i32; 4]` | C |
| `duration` | `u32` | C |
| `passive_effect_ids` | `[u32; 3]` | C |
| `passive_effect_values` | `[i32; 3]` | C |
| `cast_time_ms` | `i32` | C |
| `impact_delay_ms` | `i32` | C |
| `projectile_speed` | `i32` | C |
| `action_id` | `u32` | C |
| `action_mode` | `u32` | C |
| `action_id_2` | `u32` | C |
| `self_animation` | `u32` | C |
| `target_animation` | `u32` | C |
| `cast_effect_id` | `u32` | C |
| `effect_id` | `i32` | C |
| `target_effect_id` | `i32` | C |
| `effect_id_2` | `u32` | C |
| `effect_id_3` | `u32` | C |
| `sound_id` | `u32` | C |
| `sound_id_2` | `u32` | C |
| `sound_id_3` | `u32` | C |
| `sound_mode` | `u32` | C |
| `sound_variant_ids` | `[u32; 4]` | C |
| `model_state_id` | `u32` | C |
| `buff_effect_id` | `i32` | C |
| `special_effect_id` | `u32` | C |
| `camera_shake` | `u32` | C |
| `camera_shake_duration_ms` | `u32` | C |
| `description` | `String` | C |
| `last_stand` | `u32` | C |

#### `SkillDataTable` — crates/aika-formats/src/table/parsers.rs

| Field | Type | Status |
|---|---|---|
| `meta` | `TableMeta` | C |
| `records` | `Vec<SkillRecord>` | C |

#### `SlRecord` — crates/aika-formats/src/table/parsers.rs

| Field | Type | Status |
|---|---|---|
| `slot` | `usize` | C |
| `group` | `usize` | C |
| `slot_in_group` | `usize` | C |
| `ip` | `String` | C |
| `ip_bin` | `[u8; 4]` | C |
| `name` | `String` | C |
| `status` | `i32` | C |
| `nation_id` | `i32` | C |
| `channel_type` | `i32` | FIX |

#### `SlTable` — crates/aika-formats/src/table/parsers.rs

| Field | Type | Status |
|---|---|---|
| `meta` | `TableMeta` | C |
| `records` | `Vec<SlRecord>` | C |

#### `BoneAniRecord` — crates/aika-formats/src/table/parsers.rs

| Field | Type | Status |
|---|---|---|
| `index` | `usize` | C |
| `skeleton_name` | `String` | C |
| `bone_count` | `i32` | C |
| `part_count` | `i32` | C |
| `reserved_ptr_0x88` | `i32` | C |
| `part_counts_preview` | `[i32; 8]` | W |
| `speed_override_0x4ac` | `u32` | W |

#### `BoneAniListTable` — crates/aika-formats/src/table/parsers.rs

| Field | Type | Status |
|---|---|---|
| `meta` | `TableMeta` | C |
| `tail_bytes` | `usize` | C |
| `records` | `Vec<BoneAniRecord>` | C |

#### `AniTableEntry` — crates/aika-formats/src/table/parsers.rs

| Field | Type | Status |
|---|---|---|
| `skeleton_index` | `usize` | C |
| `slot_index` | `usize` | C |
| `action_id` | `u16` | C |
| `sound_id` | `i16` | C |
| `flag` | `u8` | W |
| `an2_name` | `String` | C |

#### `AniTable` — crates/aika-formats/src/table/parsers.rs

| Field | Type | Status |
|---|---|---|
| `meta` | `TableMeta` | C |
| `skeleton_capacity` | `usize` | C |
| `slots_per_skeleton` | `usize` | C |
| `records` | `Vec<AniTableEntry>` | C |

#### `ValidIndexSkeleton` — crates/aika-formats/src/table/parsers.rs

| Field | Type | Status |
|---|---|---|
| `skeleton_index` | `usize` | C |
| `valid_indices` | `Vec<i32>` | U |

#### `ValidIndexTable` — crates/aika-formats/src/table/parsers.rs

| Field | Type | Status |
|---|---|---|
| `meta` | `TableMeta` | C |
| `records` | `Vec<ValidIndexSkeleton>` | C |

#### `MeshListEntry` — crates/aika-formats/src/table/parsers.rs

| Field | Type | Status |
|---|---|---|
| `id` | `usize` | C |
| `object_type` | `u32` | U |
| `path` | `String` | C |

#### `MeshListTable` — crates/aika-formats/src/table/parsers.rs

| Field | Type | Status |
|---|---|---|
| `meta` | `TableMeta` | C |
| `records` | `Vec<MeshListEntry>` | C |

#### `MeshTextureEntry` — crates/aika-formats/src/table/parsers.rs

| Field | Type | Status |
|---|---|---|
| `id` | `usize` | C |
| `path` | `String` | C |

#### `MeshTextureListTable` — crates/aika-formats/src/table/parsers.rs

| Field | Type | Status |
|---|---|---|
| `meta` | `TableMeta` | C |
| `records` | `Vec<MeshTextureEntry>` | C |

#### `Coord2D` — crates/aika-formats/src/table/parsers.rs

| Field | Type | Status |
|---|---|---|
| `x` | `u32` | C |
| `y` | `u32` | C |

#### `MobPosRecord` — crates/aika-formats/src/table/parsers.rs

| Field | Type | Status |
|---|---|---|
| `slot` | `usize` | C |
| `mob_id` | `u32` | C |
| `code` | `String` | C |
| `positions` | `Vec<Coord2D>` | C |

#### `MobPosTable` — crates/aika-formats/src/table/parsers.rs

| Field | Type | Status |
|---|---|---|
| `meta` | `TableMeta` | C |
| `records` | `Vec<MobPosRecord>` | C |

#### `NpcPosRecord` — crates/aika-formats/src/table/parsers.rs

| Field | Type | Status |
|---|---|---|
| `slot` | `usize` | C |
| `npc_id` | `u32` | C |
| `x` | `u32` | C |
| `y` | `u32` | C |

#### `NpcPosTable` — crates/aika-formats/src/table/parsers.rs

| Field | Type | Status |
|---|---|---|
| `meta` | `TableMeta` | C |
| `declared_count` | `u32` | C |
| `records` | `Vec<NpcPosRecord>` | C |

#### `An2InfoRecord` — crates/aika-formats/src/table/parsers.rs

| Field | Type | Status |
|---|---|---|
| `index` | `usize` | C |
| `an2_path` | `String` | C |
| `trigger_params_preview` | `[i32; 4]` | U |

#### `An2InfoTable` — crates/aika-formats/src/table/parsers.rs

| Field | Type | Status |
|---|---|---|
| `meta` | `TableMeta` | C |
| `records` | `Vec<An2InfoRecord>` | C |

#### `SetItemRecord` — crates/aika-formats/src/table/parsers.rs

| Field | Type | Status |
|---|---|---|
| `id` | `usize` | C |
| `name` | `String` | C |
| `name_alt` | `String` | C |
| `piece_count` | `u16` | C |
| `set_effect_id` | `u16` | C |
| `item_ids` | `[u16; 12]` | C |
| `bonus_req_pieces` | `[u16; 6]` | C |
| `bonus_proc_type` | `[u16; 6]` | W |
| `bonus_chance` | `[u16; 6]` | U |
| `bonus_effect_ids` | `[u16; 6]` | C |
| `bonus_effect_values` | `[u16; 6]` | C |

#### `PackItemRecord` — crates/aika-formats/src/table/parsers.rs

| Field | Type | Status |
|---|---|---|
| `id` | `usize` | C |
| `item_ids` | `[u16; 15]` | C |
| `quantities` | `[u16; 15]` | C |
| `enchant_min` | `[u8; 15]` | C |
| `enchant_max` | `[u8; 15]` | C |

#### `RandItemRecord` — crates/aika-formats/src/table/parsers.rs

| Field | Type | Status |
|---|---|---|
| `id` | `usize` | C |
| `item_ids` | `[u32; 15]` | C |
| `quantities` | `[u16; 15]` | U |
| `weights` | `[u16; 15]` | C |
| `enchant_min` | `[u8; 15]` | C |
| `enchant_max` | `[u8; 15]` | C |
| `announce_flags` | `[u16; 15]` | U |

#### `ZoneConnectCell` — crates/aika-formats/src/table/parsers.rs

| Field | Type | Status |
|---|---|---|
| `(tuple field)` | `pub u8` | FIX |

#### `MapAttCell` — crates/aika-formats/src/table/parsers.rs

| Field | Type | Status |
|---|---|---|
| `unk_f32_0x00` | `f32` | U |
| `unk_f32_0x04` | `f32` | U |
| `view_or_fog_dist` | `f32` | C |
| `bgm_or_zone_id` | `u32` | W |

#### `SetitemEffectRecord` — crates/aika-formats/src/table/parsers.rs

| Field | Type | Status |
|---|---|---|
| `id` | `usize` | C |
| `layer0_effect_ids` | `[u16; 4]` | W |
| `part_effect_ids` | `[u16; 4]` | C |
| `mesh_or_bill_effect_ids` | `[u16; 4]` | W |
| `layer0_colors_argb` | `[u32; 4]` | W |
| `part_colors_argb` | `[u32; 4]` | C |
| `mesh_colors_argb` | `[u32; 4]` | W |
| `layer0_attach_bones` | `[u8; 4]` | W |
| `part_attach_bones` | `[u8; 4]` | W |
| `mesh_attach_bones` | `[u8; 4]` | W |

#### `DecryptedContainer` — crates/aika-formats/src/table/cipher.rs

| Field | Type | Status |
|---|---|---|
| `header` | `Vec<u8>` | C |
| `plain_body` | `Vec<u8>` | C |
| `record_count` | `usize` | C |
| `record_size` | `usize` | C |
| `stored_checksum` | `Option<u32>` | C |
| `computed_checksum` | `Option<u32>` | C |
| `roundtrip_ok` | `bool` | C |

#### `TableContainerSpec` — crates/aika-formats/src/table/cipher.rs

| Field | Type | Status |
|---|---|---|
| `header_len` | `usize` | C |
| `record_size` | `usize` | C |
| `cipher` | `CipherKind` | C |
| `checksum` | `ChecksumKind` | C |
| `checksum_start_k` | `usize` | C |
| `policy` | `ChecksumPolicy` | C |

### Visual effects (`effects.rs`)

#### `EffectPathEntry` — crates/aika-formats/src/effects.rs

| Field | Type | Status |
|---|---|---|
| `id` | `usize` | C |
| `path` | `String` | C |

#### `MeshEffectKeyframe` — crates/aika-formats/src/effects.rs

| Field | Type | Status |
|---|---|---|
| `time` | `f32` | C |
| `color_argb` | `u32` | C |
| `channels` | `[f32; 12]` | C |

#### `MeshEffectRecord` — crates/aika-formats/src/effects.rs

| Field | Type | Status |
|---|---|---|
| `id` | `usize` | C |
| `mesh_id` | `u32` | C |
| `texture_id` | `u32` | C |
| `sub_tex_or_type` | `u32` | W |
| `flags_0x0c` | `[u8; 4]` | C |
| `blend_mode` | `u32` | W |
| `timing_0x14` | `[u16; 2]` | W |
| `render_type` | `u32` | W |
| `params_0x1c` | `[u16; 2]` | C |
| `extra_flags_0x20` | `[u8; 4]` | W |
| `anim_flags_0x24` | `[u8; 6]` | W |
| `cull_distance` | `f32` | C |
| `keyframe_count` | `u32` | C |
| `lifetime_ms` | `u32` | FIX |
| `cycle_ms` | `u32` | FIX |
| `texture_cycle_ms` | `u32` | FIX |
| `keyframes` | `Vec<MeshEffectKeyframe>` | C |

#### `BillEffectKeyframe` — crates/aika-formats/src/effects.rs

| Field | Type | Status |
|---|---|---|
| `time` | `f32` | C |
| `color_argb` | `u32` | C |
| `channels` | `[f32; 7]` | C |

#### `BillEffectRecord` — crates/aika-formats/src/effects.rs

| Field | Type | Status |
|---|---|---|
| `id` | `usize` | C |
| `texture_id` | `u32` | C |
| `sub_tex_or_type` | `u32` | U |
| `flags_0x08` | `[u8; 4]` | C |
| `blend_mode` | `u32` | U |
| `timing_0x10` | `[u16; 2]` | U |
| `render_type` | `u32` | U |
| `params_0x18` | `[u16; 2]` | C |
| `cull_distance` | `f32` | C |
| `keyframe_count` | `u32` | C |
| `lifetime_ms` | `u32` | FIX |
| `cycle_ms` | `u32` | FIX |
| `texture_cycle_ms` | `u32` | FIX |
| `keyframes` | `Vec<BillEffectKeyframe>` | C |
| `tail_floats_0x150` | `[f32; 2]` | C |
| `tail_flag_0x158` | `u16` | C |
| `tail_bytes_0x15a` | `[u8; 4]` | C |

#### `DecalEffectKeyframe` — crates/aika-formats/src/effects.rs

| Field | Type | Status |
|---|---|---|
| `time` | `f32` | C |
| `color_argb` | `u32` | C |
| `channels` | `[f32; 4]` | C |

#### `DecalEffectRecord` — crates/aika-formats/src/effects.rs

| Field | Type | Status |
|---|---|---|
| `id` | `usize` | C |
| `texture_id` | `u32` | C |
| `sub_tex_or_type` | `u32` | U |
| `blend_mode` | `u32` | U |
| `scale_param_0x0c` | `f32` | U |
| `timing_0x10` | `[u16; 2]` | U |
| `render_type` | `u32` | U |
| `params_0x18` | `[u16; 2]` | C |
| `cull_distance` | `f32` | C |
| `decal_params_0x20` | `[f32; 3]` | C |
| `keyframe_count` | `u32` | C |
| `lifetime_ms` | `u32` | FIX |
| `cycle_ms` | `u32` | FIX |
| `texture_cycle_ms` | `u32` | FIX |
| `keyframes` | `Vec<DecalEffectKeyframe>` | C |
| `tail_flags_0xfc` | `[u8; 3]` | C |

#### `TailEffectRecord` — crates/aika-formats/src/effects.rs

| Field | Type | Status |
|---|---|---|
| `id` | `usize` | C |
| `texture_id` | `u32` | C |
| `sub_tex_or_type` | `u32` | U |
| `blend_mode` | `u32` | U |
| `param_0x0c` | `u16` | C |
| `flags_0x0e` | `[u8; 2]` | C |
| `timing_0x10` | `[u16; 2]` | U |
| `cull_distance` | `f32` | C |
| `flags_0x18` | `[u8; 2]` | C |
| `keyframe_count` | `u32` | C |
| `lifetime_ms` | `u32` | FIX |
| `cycle_ms` | `u32` | FIX |
| `texture_cycle_ms` | `u32` | FIX |
| `key_times` | `Vec<f32>` | C |
| `key_colors_argb` | `Vec<u32>` | C |

#### `ParticleKeyframe` — crates/aika-formats/src/effects.rs

| Field | Type | Status |
|---|---|---|
| `time` | `f32` | C |
| `color_argb` | `u32` | C |
| `position_xyz` | `[f32; 3]` | C |
| `size_xy` | `[f32; 2]` | C |
| `rotation_xyz` | `[f32; 3]` | C |
| `cycle_radius_xyz` | `[f32; 3]` | C |
| `flip_loop_wave` | `f32` | C |

#### `ParticleTrack` — crates/aika-formats/src/effects.rs

| Field | Type | Status |
|---|---|---|
| `track_index` | `u8` | C |
| `keyframes` | `Vec<ParticleKeyframe>` | C |

#### `ParticleEffectRecord` — crates/aika-formats/src/effects.rs

| Field | Type | Status |
|---|---|---|
| `id` | `usize` | C |
| `mesh_id` | `i32` | C |
| `texture_id` | `u32` | C |
| `texture_count` | `u32` | C |
| `texture_coord_x` | `u8` | C |
| `texture_coord_y` | `u8` | C |
| `texture_coord_z` | `u16` | C |
| `rotation_random_xyz` | `[u8; 3]` | C |
| `position_random_mode` | `u8` | C |
| `area` | `u8` | C |
| `height` | `u8` | C |
| `alpha_mode` | `u16` | C |
| `zurite` | `u8` | C |
| `fog` | `u8` | C |
| `server_color` | `u8` | C |
| `resistance_over` | `u8` | C |
| `use_direction` | `u8` | C |
| `use_direction_extra` | `[u8; 2]` | W |
| `emitter_params` | `[f32; 8]` | C |
| `visible_term` | `u16` | C |
| `acceleration` | `u16` | C |
| `bone_rotation` | `i32` | C |
| `flip_loop_time` | `u16` | C |
| `texture_loop_alpha` | `u16` | C |
| `keyframe_count` | `u32` | C |
| `particle_count` | `u32` | C |
| `cull_distance` | `f32` | C |
| `lifetime_ms` | `u32` | C |
| `cycle_ms` | `u32` | C |
| `texture_cycle_ms` | `u32` | C |
| `tracks` | `Vec<ParticleTrack>` | C |

#### `SkillEffectRecord` — crates/aika-formats/src/effects.rs

| Field | Type | Status |
|---|---|---|
| `id` | `usize` | C |
| `effect_types` | `[u8; 16]` | C |
| `effect_ids` | `[u16; 16]` | C |
| `raw_u32_head` | `[u32; 4]` | W |

#### `ContainEffectChild` — crates/aika-formats/src/effects.rs

| Field | Type | Status |
|---|---|---|
| `slot` | `u8` | C |
| `effect_type` | `u8` | C |
| `effect_id` | `u32` | C |
| `flags` | `u8` | U |
| `phase` | `f32` | C |
| `offset_xyz` | `[f32; 3]` | C |
| `color_argb` | `u32` | C |

#### `ContainEffectRecord` — crates/aika-formats/src/effects.rs

| Field | Type | Status |
|---|---|---|
| `id` | `usize` | C |
| `lifetime_ms` | `u32` | C |
| `period_ms` | `u32` | U |
| `cycle_ms` | `u32` | U |
| `children` | `Vec<ContainEffectChild>` | C |

### Animation and skeleton (`an2.rs`, `bon.rs`)

#### `An2HeaderEvent` — crates/aika-formats/src/an2.rs

| Field | Type | Status |
|---|---|---|
| `frame` | `u32` | C |
| `flags` | `u8` | C |

#### `An2TrailWindow` — crates/aika-formats/src/an2.rs

| Field | Type | Status |
|---|---|---|
| `slot` | `u8` | C |
| `trail0_start` | `u8` | C |
| `trail1_start` | `u8` | C |
| `trail0_end` | `u8` | C |
| `trail1_end` | `u8` | C |

#### `An2Header` — crates/aika-formats/src/an2.rs

| Field | Type | Status |
|---|---|---|
| `version` | `u32` | C |
| `total_node_count` | `u32` | FIX |
| `num_frames` | `u32` | C |
| `animated_bone_count` | `u32` | C |
| `event_count` | `u32` | C |
| `events` | `Vec<An2HeaderEvent>` | C |
| `trail_windows` | `Vec<An2TrailWindow>` | C |

#### `An2Key` — crates/aika-formats/src/an2.rs

| Field | Type | Status |
|---|---|---|
| `scale` | `[f32; 3]` | C |
| `translation` | `[f32; 3]` | C |
| `rotation_xyzw` | `[f32; 4]` | C |

#### `An2File` — crates/aika-formats/src/an2.rs

| Field | Type | Status |
|---|---|---|
| `header` | `An2Header` | C |
| `keys` | `Vec<An2Key>` | C |
| `normalized_quat_count` | `usize` | C |

#### `An2ChunkSkeletonInfo` — crates/aika-formats/src/an2.rs

| Field | Type | Status |
|---|---|---|
| `slot_index` | `usize` | C |
| `bone_count` | `u32` | C |
| `clip_count` | `usize` | C |
| `total_frames` | `u32` | C |
| `has_scale` | `bool` | C |
| `trans_bytes` | `u32` | C |
| `scale_bytes` | `u32` | C |

#### `An2ChunkSummary` — crates/aika-formats/src/an2.rs

| Field | Type | Status |
|---|---|---|
| `total_slots` | `usize` | C |
| `active_skeletons` | `usize` | C |
| `v2_skeletons` | `usize` | C |
| `v3_skeletons` | `usize` | C |
| `total_clips` | `usize` | C |
| `total_frames` | `u64` | C |
| `bytes_consumed` | `usize` | C |
| `skeletons` | `Vec<An2ChunkSkeletonInfo>` | C |

#### `BonEntry` — crates/aika-formats/src/bon.rs

| Field | Type | Status |
|---|---|---|
| `raw_parent_id` | `i32` | C |
| `bone_id` | `i32` | C |
| `parent_index` | `Option<usize>` | C |

#### `BonFile` — crates/aika-formats/src/bon.rs

| Field | Type | Status |
|---|---|---|
| `bones` | `Vec<BonEntry>` | C |
| `root_indices` | `Vec<usize>` | C |
| `has_self_parent_root` | `bool` | C |

### Meshes (`ms3.rs`, `msh.rs`)

#### `Ms3Header` — crates/aika-formats/src/ms3.rs

| Field | Type | Status |
|---|---|---|
| `magic` | `u32` | C |
| `render_flag_0x04` | `u32` | U |
| `render_layer_0x08` | `i32` | U |
| `has_lightmap` | `u32` | C |
| `texture_group_count` | `u32` | C |
| `mesh_count` | `u32` | U |
| `vertex_flags` | `u32` | C |

#### `Ms3TextureGroup` — crates/aika-formats/src/ms3.rs

| Field | Type | Status |
|---|---|---|
| `declared_count` | `u32` | C |
| `lightmap` | `Option<String>` | C |
| `textures` | `Vec<String>` | C |

#### `Ms3BoundingBox` — crates/aika-formats/src/ms3.rs

| Field | Type | Status |
|---|---|---|
| `min` | `[f32; 3]` | C |
| `max` | `[f32; 3]` | C |

#### `Ms3Vertex` — crates/aika-formats/src/ms3.rs

| Field | Type | Status |
|---|---|---|
| `position` | `[f32; 3]` | C |
| `normal` | `Option<[f32; 3]>` | C |
| `color_rgba` | `Option<[u8; 4]>` | FIX |
| `uv` | `[f32; 2]` | FIX |
| `lightmap_uv` | `Option<[f32; 2]>` | FIX |

#### `Ms3Subset` — crates/aika-formats/src/ms3.rs

| Field | Type | Status |
|---|---|---|
| `texture_index` | `u16` | C |
| `num_faces` | `u16` | C |
| `start_face` | `u32` | C |
| `num_verts` | `u32` | C |
| `start_vert` | `u32` | C |
| `bbox` | `Ms3BoundingBox` | C |

#### `Ms3Chunk` — crates/aika-formats/src/ms3.rs

| Field | Type | Status |
|---|---|---|
| `chunk_type` | `u16` | C |
| `position_count` | `u32` | C |
| `vertex_count` | `u32` | C |
| `triangle_count` | `u32` | C |
| `normal_count` | `u32` | U |
| `bounding_center` | `[f32; 3]` | C |
| `reserved_0x1e` | `u32` | C |
| `vertices` | `Vec<Ms3Vertex>` | C |
| `triangles` | `Vec<[u16; 3]>` | C |
| `subsets` | `Vec<Ms3Subset>` | C |
| `empty_bbox` | `Option<Ms3BoundingBox>` | U |

#### `Ms3File` — crates/aika-formats/src/ms3.rs

| Field | Type | Status |
|---|---|---|
| `header` | `Ms3Header` | C |
| `vertex_format` | `Ms3VertexFormat` | FIX |
| `texture_groups` | `Vec<Ms3TextureGroup>` | C |
| `chunks` | `Vec<Ms3Chunk>` | C |
| `is_empty_placeholder` | `bool` | U |

#### `Cursor` — crates/aika-formats/src/ms3.rs

| Field | Type | Status |
|---|---|---|
| `data` | `&'a [u8]` | N/A |
| `pos` | `usize` | N/A |

#### `MshHeader` — crates/aika-formats/src/msh.rs

| Field | Type | Status |
|---|---|---|
| `version` | `u32` | C |
| `reserved_0x04` | `u32` | C |
| `skeleton_slot` | `u32` | FIX |
| `fvf` | `u32` | C |
| `vertex_stride` | `u32` | C |
| `num_influences` | `u32` | C |
| `bone_count` | `u32` | C |
| `vertex_count` | `u32` | C |
| `index_count` | `u32` | C |

#### `MshVertex` — crates/aika-formats/src/msh.rs

| Field | Type | Status |
|---|---|---|
| `position` | `[f32; 3]` | C |
| `normal` | `[f32; 3]` | C |
| `uv` | `[f32; 2]` | C |
| `bone_indices` | `[u8; 4]` | C |
| `weights` | `[f32; 4]` | C |

#### `MshFile` — crates/aika-formats/src/msh.rs

| Field | Type | Status |
|---|---|---|
| `header` | `MshHeader` | C |
| `fvf` | `MshFvf` | C |
| `inverse_bind_matrices` | `Vec<[f32; 16]>` | C |
| `bone_ids` | `Vec<i32>` | C |
| `vertices` | `Vec<MshVertex>` | C |
| `indices` | `Vec<u16>` | C |
| `trailing_flags` | `u16` | C |
| `normalized_weight_count` | `usize` | C |

#### `Cursor` — crates/aika-formats/src/msh.rs

| Field | Type | Status |
|---|---|---|
| `data` | `&'a [u8]` | N/A |
| `pos` | `usize` | N/A |

### Maps (`map.rs`)

#### `Cursor` — crates/aika-formats/src/map.rs

| Field | Type | Status |
|---|---|---|
| `data` | `&'a [u8]` | N/A |
| `pos` | `usize` | N/A |

#### `HgtFile` — crates/aika-formats/src/map.rs

| Field | Type | Status |
|---|---|---|
| `width` | `usize` | C |
| `height` | `usize` | C |
| `header_version` | `Option<u32>` | U |
| `heights` | `Vec<i16>` | C |

#### `AttFile` — crates/aika-formats/src/map.rs

| Field | Type | Status |
|---|---|---|
| `width` | `usize` | C |
| `height` | `usize` | C |
| `cells` | `Vec<u16>` | C |

#### `ClrFile` — crates/aika-formats/src/map.rs

| Field | Type | Status |
|---|---|---|
| `width` | `usize` | U |
| `height` | `usize` | U |
| `rgb565` | `Vec<u16>` | U |

#### `AkmTileCell` — crates/aika-formats/src/map.rs

| Field | Type | Status |
|---|---|---|
| `layer0_tile_id` | `u16` | C |
| `layer0_rot` | `u8` | C |
| `pad_0x03` | `u8` | U |
| `layer1_tile_id` | `u16` | C |
| `layer1_rot` | `u8` | C |
| `pad_0x07` | `u8` | W |
| `pad_0x08` | `u8` | W |
| `pad_0x09` | `u8` | U |

#### `AkmEnvironmentFooter` — crates/aika-formats/src/map.rs

| Field | Type | Status |
|---|---|---|
| `fog_color` | `[u8; 4]` | C |
| `env_id` | `u16` | W |
| `weather_kind` | `u8` | C |
| `unused_0x07` | `u8` | C |
| `fog_start` | `f32` | C |
| `fog_end` | `f32` | C |
| `sun_diffuse` | `[u8; 4]` | C |
| `sun_ambient` | `[u8; 4]` | C |
| `ambient_rgb_scale` | `[f32; 3]` | C |
| `extra_colors` | `[[u8; 4]; 7]` | U |
| `tail_floats` | `[f32; 4]` | U |

#### `AkmFile` — crates/aika-formats/src/map.rs

| Field | Type | Status |
|---|---|---|
| `zone_tag_len` | `u8` | C |
| `zone_tag` | `[u8; 3]` | C |
| `sector_x` | `u8` | C |
| `sector_y` | `u8` | C |
| `tiles` | `Vec<AkmTileCell>` | C |
| `vertex_heights` | `Vec<i16>` | C |
| `light_params` | `[[u8; 4]; 16]` | C |
| `tail_floats` | `[f32; 4]` | U |

#### `ZDatObject` — crates/aika-formats/src/map.rs

| Field | Type | Status |
|---|---|---|
| `mesh_id` | `u32` | C |
| `pos_x` | `f32` | C |
| `pos_z` | `f32` | C |
| `pos_y` | `f32` | C |
| `rot_rad` | `[f32; 3]` | C |
| `color_flags` | `u32` | W |
| `scale_xz` | `f32` | C |
| `scale_y` | `f32` | C |

#### `ZDatFile` — crates/aika-formats/src/map.rs

| Field | Type | Status |
|---|---|---|
| `sector_x` | `u8` | C |
| `sector_y` | `u8` | C |
| `objects` | `Vec<ZDatObject>` | C |

#### `SclFile` — crates/aika-formats/src/map.rs

| Field | Type | Status |
|---|---|---|
| `scales` | `Vec<[f32; 2]>` | C |

#### `NviCell` — crates/aika-formats/src/map.rs

| Field | Type | Status |
|---|---|---|
| `sector_x` | `u32` | C |
| `sector_y` | `u32` | C |
| `sub_x` | `u32` | C |
| `sub_y` | `u32` | C |
| `vertices` | `Vec<[f32; 3]>` | C |
| `triangles` | `Vec<[u16; 3]>` | C |

#### `NviFile` — crates/aika-formats/src/map.rs

| Field | Type | Status |
|---|---|---|
| `magic` | `u32` | C |
| `sector_groups` | `u32` | C |
| `cells` | `Vec<NviCell>` | C |

### Textures, UI, and BC7 (`jit.rs`, `ui.rs`, `bc7.rs`)

#### `JitHeader` — crates/aika-formats/src/jit.rs

| Field | Type | Status |
|---|---|---|
| `variant` | `JitVariant` | C |
| `width` | `u32` | C |
| `height` | `u32` | C |
| `has_extra_mips` | `bool` | C |
| `tga_bpp` | `Option<u8>` | C |
| `tga_rle` | `bool` | C |
| `truncated_tail_bytes` | `usize` | FIX |
| `dxgi_format` | `Option<u32>` | C |

#### `DecodedJit` — crates/aika-formats/src/jit.rs

| Field | Type | Status |
|---|---|---|
| `header` | `JitHeader` | C |
| `rgba` | `Vec<u8>` | C |

#### `UiTextureEntry` — crates/aika-formats/src/ui.rs

| Field | Type | Status |
|---|---|---|
| `id` | `usize` | C |
| `path` | `String` | C |

#### `TextureSetFrame` — crates/aika-formats/src/ui.rs

| Field | Type | Status |
|---|---|---|
| `texture_index` | `i32` | C |
| `x` | `i32` | C |
| `y` | `i32` | C |
| `width` | `i32` | C |
| `height` | `i32` | C |
| `offset_x` | `i32` | C |
| `offset_y` | `i32` | C |

#### `TextureSet` — crates/aika-formats/src/ui.rs

| Field | Type | Status |
|---|---|---|
| `id` | `i32` | C |
| `frames` | `Vec<TextureSetFrame>` | C |

#### `StrDefEntry` — crates/aika-formats/src/ui.rs

| Field | Type | Status |
|---|---|---|
| `id` | `usize` | C |
| `text` | `String` | C |

#### `ColoredTextLine` — crates/aika-formats/src/ui.rs

| Field | Type | Status |
|---|---|---|
| `color_hex` | `String` | FIX |
| `text` | `String` | C |

#### `YPointNode` — crates/aika-formats/src/ui.rs

| Field | Type | Status |
|---|---|---|
| `id` | `i32` | C |
| `x` | `i32` | C |
| `y` | `i32` | C |

#### `YPointLink` — crates/aika-formats/src/ui.rs

| Field | Type | Status |
|---|---|---|
| `link_id` | `i32` | C |
| `from_id` | `i32` | C |
| `to_id` | `i32` | C |

#### `UiWidgetRecord` — crates/aika-formats/src/ui.rs

| Field | Type | Status |
|---|---|---|
| `offset` | `usize` | C |
| `widget_type` | `i32` | C |
| `id` | `i32` | U |
| `parent_id` | `i32` | U |
| `texture_id` | `i32` | U |
| `x` | `i32` | U |
| `y` | `i32` | U |
| `width` | `i32` | U |
| `height` | `i32` | U |
| `color` | `u32` | U |
| `string_id` | `Option<i32>` | U |
| `inline_text` | `Option<String>` | U |

#### `ModeInfo` — crates/aika-formats/src/bc7.rs

| Field | Type | Status |
|---|---|---|
| `ns` | `usize` | C |
| `pb` | `usize` | C |
| `rb` | `usize` | C |
| `isb` | `usize` | C |
| `cb` | `usize` | C |
| `ab` | `usize` | C |
| `epb` | `usize` | C |
| `spb` | `usize` | C |
| `ib` | `usize` | C |
| `ib2` | `usize` | C |

#### `BitReader` — crates/aika-formats/src/bc7.rs

| Field | Type | Status |
|---|---|---|
| `lo` | `u64` | C |
| `hi` | `u64` | C |
| `pos` | `usize` | C |

## Derived structs (88)

These are not Aika file fields in the sense above: they are IR mirrors, profile schema, or tool configuration/output/report types. The per-struct classification and notes from the derived audit are summarized here; field names/types of the 34 Aika-derived schemas were checked against the format structs and docs.

| File | Structs | Classification |
|---|---:|---|
| `crates/aika-formats/src/lib.rs` | 1 | asset probe (tool output) |
| `crates/aika-formats/src/naming.rs` | 4 | naming/export manifest (tool output) |
| `crates/aika-ir/src/lib.rs` | 22 | intermediate representation (20 Aika mirrors + SceneNodeIr/SceneIr tool scene; MeshIr unproven/legacy) |
| `crates/aika-profile/src/config.rs` | 3 | profile config resolution (tool config) |
| `crates/aika-profile/src/detect.rs` | 3 | profile detection report (tool output) |
| `crates/aika-profile/src/lib.rs` | 1 | ProfileRegistry (tool registry) |
| `crates/aika-profile/src/schema.rs` | 15 | profile schema (14 Aika-derived specs/sections + profile registry) |
| `crates/aika-convert/src/animations.rs` | 5 | animation audit/sidecar export (tool output) |
| `crates/aika-convert/src/batch.rs` | 2 | batch report (tool output) |
| `crates/aika-convert/src/character.rs` | 2 | character/skin audit (tool output) |
| `crates/aika-convert/src/effects.rs` | 4 | effect audit/export JSON (tool output) |
| `crates/aika-convert/src/glb.rs` | 1 | glTF helper (tool output) |
| `crates/aika-convert/src/lib.rs` | 3 | texture batch report (tool output) |
| `crates/aika-convert/src/main.rs` | 1 | CLI arguments (tool config) |
| `crates/aika-convert/src/maps.rs` | 8 | map sector export/audit (tool output) |
| `crates/aika-convert/src/meshes.rs` | 4 | mesh batch report (tool output) |
| `crates/aika-convert/src/pack.rs` | 4 | runtime pack manifest/report (tool output) |
| `crates/aika-convert/src/tables.rs` | 1 | cross-reference check report (tool output) |
| `crates/aika-convert/src/ui.rs` | 2 | UI/audio export report (tool output) |
| `crates/aika-inspect/src/main.rs` | 2 | CLI arguments/stats (tool config/report) |

### Derived struct names

- `crates/aika-formats/src/lib.rs`: `AssetProbe`
- `crates/aika-formats/src/naming.rs`: `ManifestEntry`, `NameCollision`, `ExportManifest`, `NameRegistry`
- `crates/aika-ir/src/lib.rs`: `TextureIr`, `MaterialIr`, `MeshPrimitiveIr`, `StaticMeshIr`, `BoneIr`, `SkinnedPrimitiveIr`, `SkinnedCharacterIr`, `AnimationEventIr`, `AnimationTrailWindowIr`, `BoneChannelIr`, `AnimationClipIr`, `VertexIr`, `MeshIr`, `BoneNodeIr`, `SkeletonIr`, `BoneKeyframeIr`, `AnimationIr`, `TerrainIr`, `PlacedObjectIr`, `NavMeshIr`, `SceneNodeIr`, `SceneIr`
- `crates/aika-profile/src/config.rs`: `ConfiguredClient`, `ClientConfig`, `ResolvedClient`
- `crates/aika-profile/src/detect.rs`: `SignatureMatch`, `ProfileScore`, `DetectionReport`
- `crates/aika-profile/src/lib.rs`: `ProfileRegistry`
- `crates/aika-profile/src/schema.rs`: `DetectSpec`, `TableContainerSpec`, `ItemListTableSpec`, `SkillDataTableSpec`, `SlTableSpec`, `BoneAniListTableSpec`, `AniTableSpec`, `TablesSpec`, `VersionNumSpec`, `MagicNumSpec`, `VersionsListSpec`, `FormatsSpec`, `AkmSpec`, `FeaturesSpec`, `VersionProfile`
- `crates/aika-convert/src/animations.rs`: `ClipMotionSanity`, `ClientAn2AuditReport`, `ClipEventsSidecar`, `SidecarEvent`, `SidecarTrailWindow`
- `crates/aika-convert/src/batch.rs`: `BatchFailure`, `BatchKindReport`
- `crates/aika-convert/src/character.rs`: `SkinnedPartInput`, `ClientSkinAuditReport`
- `crates/aika-convert/src/effects.rs`: `EffectTableAudit`, `ClientEffectAuditReport`, `ExportedEffectKeyframe`, `ExportedEffectJson`
- `crates/aika-convert/src/glb.rs`: `AlphaClassification`
- `crates/aika-convert/src/lib.rs`: `VariantStats`, `FailedTexture`, `BatchTextureReport`
- `crates/aika-convert/src/main.rs`: `Cli`
- `crates/aika-convert/src/maps.rs`: `SectorInventory`, `SectorExportOptions`, `SectorExportReport`, `PlacedObjectJson`, `AttSummaryJson`, `NavMeshJson`, `SectorExportBundle`, `ClientMapAuditReport`
- `crates/aika-convert/src/meshes.rs`: `TextureResolver`, `MaterialAlphaInfo`, `MeshExportRecord`, `MeshBatchReport`
- `crates/aika-convert/src/pack.rs`: `PackAsset`, `PackFailure`, `PackManifest`, `PackReport`
- `crates/aika-convert/src/tables.rs`: `RefCheckSummary`
- `crates/aika-convert/src/ui.rs`: `UiExportReport`, `AudioExportReport`
- `crates/aika-inspect/src/main.rs`: `Cli`, `GroupStats`

## Testing/verification state

- `cargo test --workspace` (no game assets) passes after the fixes.
- `cargo test -p aika-formats --lib` passes (39 tests at this commit).
- Real-data scans run during the audit: all 12 table types, 3,211 loose `.an2` (exact size invariant), 12,186 `.jit`, 2,889 `.ms3` (exact EOF/indices), 6,051 `.msh` (exact size/skinning), 174 sectors (`.hgt`/`.akm`/`.att`/`.clr`/`.zdat`), and all effect tables. Details are in the working audit notes and the client function/data checks summarized above.
- `tests/golden/*.sha256` real-asset hashes were not regenerated: the only locally available full client is the hybrid `header12_suffix11_sl72` asset tree, whose goldens are already documented as awaiting an official client refresh. The MS3 color-stream fix and JIT tail fix will change the output of affected assets, so those hashes must be refreshed on an official client before relying on `--features real-assets`.
