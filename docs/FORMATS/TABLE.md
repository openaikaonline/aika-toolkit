# Binary Data Tables (`.bin`)

Use this reference to connect table inputs, JSON output, and observed fields. File layouts and meanings can differ by profile; see [extraction coverage](../EXTRACTION-COVERAGE.md) for known gaps.

This document specifies the container framing, positional obfuscation ciphers, checksum algorithm, and core per-table binary/JSON schemas for Aika Online static `.bin` data tables implemented in `aika-formats::table`.

All paths below use generic `<client>/...` placeholders. Many version-dependent parameters are loaded from `profiles/*.toml`. Some additional table exporters use fixed layouts; see §2 for their files and validation rules.

---

## 1. Container Layout `[CONFIRMED]`

Obfuscated root tables (`ItemList<suffix>.bin`, `SkillData<suffix>.bin`) use the following container framing:

| Offset | Size | Field | Status | Notes |
| :--- | :--- | :--- | :--- | :--- |
| `0x00` | `header_len` (`0` or `12`) | `header` | `[CONFIRMED]` | Optional 12-byte plaintext header in newer profiles (bytes `0..2` carry a 2-letter ASCII tag observed in the profile, followed by 10 metadata bytes); absent (`0` bytes) in earlier profiles. |
| `header_len` | `N * record_size` | `body` | `[CONFIRMED]` | Fixed-stride record array, obfuscated by the table's `cipher` (`record_size` and `cipher` come from the active profile). |
| `header_len + N * record_size` | `0` or `4` | `checksum` | `[CONFIRMED]` | Optional little-endian `u32` plaintext checksum (`sum32`), present when `checksum = "sum32"`. |

Size invariant verified on 100% of records:

```text
file_size == header_len + (record_count * record_size) + trailer_len
```

where `trailer_len = 4` for `sum32` and `0` for `none`.

Unencrypted tables such as `Ani/*`, `Objects/*`, `Texture/*`, `Effect/An2Info.bin`, `UI/MobPos.bin`, and `UI/npcpos.bin` have `header_len = 0`, `cipher = "none"`, and `checksum = "none"`, except that `UI/npcpos.bin` and `Effect/An2Info.bin` begin with a 4-byte `u32` record/entry count. `UI/SetItem.bin`, `UI/MN.bin`, and `UI/curse.bin` are encoded exceptions described in §2.

---

## 2. Positional Ciphers & Constants

Algorithm identifiers are referenced by name from `profiles/*.toml` and implemented in `crates/aika-formats/src/table/cipher.rs`. Every cipher is bijective byte-for-byte (`encrypt(decrypt(x)) == x`).

| Profile Identifier | Key Length | Decrypt Formula (byte index `i` from `0`) | Encrypt Formula | Status | Tables Observed |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `none` | — | `b` | `b` | `[CONFIRMED]` | `Ani/*`, `Objects/*`, `Texture/*`, `UI/MobPos.bin`, `UI/npcpos.bin`, `Effect/An2Info.bin` |
| `bin_key_1` | 102 B | `(b - (i + K1[i % 102])) mod 256` | `(b + (i + K1[i % 102])) mod 256` | `[CONFIRMED]` | `ItemList*.bin`, `PI.bin`, `SetItem*.bin` |
| `bin_key_2` | 107 B | `(b - (i + K2[i % 107])) mod 256` | `(b + (i + K2[i % 107])) mod 256` | `[CONFIRMED]` | `SkillData*.bin`, obfuscated UI tables |
| `bin_key_3` | selected key (`60..91` B; BR/TK `75` B) | `(b - (i * key[i % klen])) mod 256` | `(b + (i * key[i % klen])) mod 256` | `[CONFIRMED]` | `Env/CData.bin` (4 × `[6,400 B payload][4 B trailer]` blocks with a region-selected key) |
| `mod5` | — | `(b - (i % 5)) mod 256` | `(b + (i % 5)) mod 256` | `[CONFIRMED]` | `SL.bin` |
| `mn` | — | `(b - i) mod 256` | `(b + i) mod 256` | `[CONFIRMED]` | `UI/MN.bin` |
| `curse` | — | `!b` (bitwise NOT) | `!b` | `[CONFIRMED]` | `UI/curse.bin` |

### Key Constants

- **`BIN_KEY_1` (102 bytes) `[CONFIRMED]`**: EUC-KR encoded byte sequence starting with `BE C6 C0 CC C5 DB 20 B8 ...` (exact 102-byte constant defined in `aika-formats::table::cipher::BIN_KEY_1`). Validated via exact `sum32` checksum match and clean CP1252 strings on `ItemList*.bin` across multiple client families.
- **`BIN_KEY_2` (107 bytes) `[CONFIRMED]`**: EUC-KR encoded byte sequence starting with `C0 CC B0 C5 20 C0 D0 C1 ...` (exact 107-byte constant defined in `aika-formats::table::cipher::BIN_KEY_2`). Validated via exact `sum32` checksum match and clean CP1252 strings on `SkillData*.bin` across multiple client families.
- **`BIN_KEY_3` (75 bytes) `[CONFIRMED]`**: EUC-KR encoded byte sequence starting with `BF EC B8 AE B8 F0 B5 CE ...` (defined in `aika-formats::table::cipher::BIN_KEY_3`). This is the BR key (client index 6). The TK client (index 11) uses a different 75-byte EUC-KR key starting `B5 A5 C0 CC ...`; the client selects among 9 NUL-terminated keys of 60..91 bytes. The toolkit currently ships only the BR key.

### Plaintext Checksum (`sum32`) `[CONFIRMED]`

Computed over the **decrypted** body (`plain_body`) of `N` records of length `R`, starting at byte offset `start_k` within each record:

$$\text{sum32} = \left( \sum_{j=0}^{N-1} \sum_{k=\text{start\_k}}^{R-1} \left( j \cdot k + \text{plain}[j \cdot R + k] \right) \right) \bmod 2^{32}$$

- `ItemList*.bin`: `checksum_start_k = 192` (`0xC0`) `[CONFIRMED]`
- `SkillData*.bin`: `checksum_start_k = 72` (`0x48`) `[CONFIRMED]`
- `UI/SetItem.bin`: `checksum_start_k = 64` (`0x40`) `[CONFIRMED]` (`0` B header, 216-byte records, `bin_key_1`); the slot count varies by client and is derived from the file size.

The `table` command also exports `set_item`, `pack_item`, `rand_item`, `map_att`,
`zone_connect`, and `setitem_effect` as JSON. `table all` includes these files
when present. SetItem checksum failures are rejected unless `--warn-checksum`
is selected. MapAtt and ZoneConnect currently resolve the `01` grid only;
unknown fields retain their historical labels and semantics remain unverified.

---

## 3. Common JSON Export Envelope `[CONFIRMED]`

Every table exported via `aika-convert table <name|file>` emits deterministic pretty-printed JSON with a top-level `meta` object and a `records` array (empty/inactive slots are omitted from `records` while their slot indices are preserved in `id`/`slot`/`index`):

```json
{
  "meta": {
    "table": "item_list",
    "total_slots": 31000,
    "active_records": 18921,
    "record_size": 464,
    "header_hex": "...",
    "checksum_hex": "0x85C64CC6",
    "checksum_ok": true,
    "roundtrip_ok": true
  },
  "records": [ ... ]
}
```

Tables that decode text through the profile encoding (`ItemList`, `SkillData`, and `SL`) use the profile's `string_encoding` (Windows-1252 in the Brazilian profiles; CP949 with a CP1252 fallback in the Taiwanese profiles); their JSON `meta.encoding_counts` records the selected encodings. Other tables use fixed CP1252 decoding and omit `encoding_counts` when it is empty.

---

## 4. Per-Table Schemas

### 4.1 `ItemList<suffix>.bin` (`item_list`)

- **Container**: `header_len` (`0` or `12`), `cipher = "bin_key_1"`, `checksum = "sum32"`, `checksum_start_k = 192` (`0xC0`); confirmed on the BR `ItemList6.bin` and TK `ItemList11.bin` checksums.
- **Record size**: `464` B (modern profiles) or `448` B (earlier profiles, configured in `profiles/*.toml`). Fields beyond the record end decode as `0` (for example, `can_sealed` at `0x1CC` in 448-byte records); `0x1B8` and `0x1BA` are still present in 448-byte records.
- **Observed counts**: `31,000` slots (`18,921` active in `header12_suffix6_sl304`; `17,792` active in `header12_suffix11_sl72`).
- **Layout source**: cross-checked byte-for-byte against the game's `TItemFromList` record definition (`Src/Data/FilesData.pas`, 464 B) and the client tables.

| Offset | Type | JSON Field | Status | Notes |
| :--- | :--- | :--- | :--- | :--- |
| `0x000` | `char[64]` | `name` | `[CONFIRMED]` | Primary display name (server struct: `Name`) |
| `0x040` | `char[64]` | `name_alt` | `[CONFIRMED]` | Secondary/alternate name (server struct: `NameEnglish`) |
| `0x080` | `char[128]` | `description` | `[CONFIRMED]` | Tooltip description |
| `0x100` | `u16` | `is_stackable` | `[CONFIRMED]` | `CanAgroup` (low byte) + `Unknow` (high byte) |
| `0x102` | `u16` | `item_type` | `[CONFIRMED]` | Item category / equipment slot |
| `0x104` | `u32` | `use_flag_0x104` | `[UNKNOWN]` | Purpose not identified in the inspected client paths; ten faction-ore items carry values in `919..=930` and all other items store `0` |
| `0x108` | `i32` | `subtype_0x108` | `[CONFIRMED]` | Material type index shown by the client tooltip as "Tipo de Material: <name>" (1 Mineral, 2 Couro, 3 Tecido, 4 Joia, 5 Essência, 6 Objeto Natural, 7 Outro; 0 = none). The JSON name `subtype_0x108` is historical and not a client sub-type |
| `0x10C` | `u16` | `use_effect` | `[CONFIRMED]` | Low 16 bits of the 32-bit use parameter (`UseEffect` in the server struct); incomplete for the 24 BR items whose high 16 bits are non-zero |
| `0x10C` | `u32` | `effect_group_0x10c` | `[CONFIRMED]` | Full 32-bit client use parameter: a use-effect index for regular items, or a direct amount for coupon/currency items (e.g. 100000 on the 100,000-gold coupon). `use_effect` is the low-16-bit view of the same field; the `effect_group_0x10c` name is historical |
| `0x114` | `u32` | `delay_use` | `[OUT-OF-SCOPE]` | Use delay |
| `0x118` | `u32` | `price_honor` | `[OUT-OF-SCOPE]` | Honor price |
| `0x11C` | `u32` | `price_medal` | `[OUT-OF-SCOPE]` | Medal price |
| `0x120` | `u32` | `price_gold` | `[OUT-OF-SCOPE]` | Server-structured gold price |
| `0x124` | `u32` | `buy_price` | `[CONFIRMED]` | Gold buy price (server struct name: `SellPrince`) |
| `0x128` | `u32` | `sell_price` | `[CONFIRMED]` | Gold sell price (server struct name: `Null_0`) |
| `0x12C` | `u16` | `class_requirement` | `[CONFIRMED]` | Class and rank composite. The client compares the class using integer division by 10. The CLI retains `class_mask` as an alias for this value. |
| `0x12E` | `u16` | `skin_index` | `[CONFIRMED]` | Client `SkinIndex` (1-based; the client stores `value - 1` as the actor skin index and reports "Wrong SkinIndex" when negative). It is not a mesh id or an `Objects/MeshList.bin` index; `mesh_id_equip` remains a JSON compatibility alias |
| `0x130` | `u16` | `mesh_id_variant` | `[CONFIRMED]` | First of four equipment mesh ids at `0x130..0x136`; the client selects them per equipment/body part |
| `0x132..0x136` | `[u16; 3]` | `mesh_variants_extra` | `[CONFIRMED]` | Remaining equipment mesh ids (`0x132`, `0x134`, `0x136`) |
| `0x138` | `u16` | `texture_id` | `[CONFIRMED]` | First of four equipment texture ids at `0x138..0x13E`, paired with the mesh slots |
| `0x13A..0x13E` | `[u16; 3]` | `texture_variants_extra` | `[CONFIRMED]` | Remaining equipment texture ids (`0x13A`, `0x13C`, `0x13E`) |
| `0x140` | `u16` | `icon_id` | `[CONFIRMED]` | Icon atlas index (`UI/ItemIcons*.jit`) |
| `0x142` | `u16` | `max_stack` | `[CONFIRMED]` | Maximum stack count |
| `0x144` | `u16` | `tint_id` | `[CONFIRMED]` | Raw `Conjunto`/appearance group word; the client reads the low byte as an equipment color/tint and tooltip gate. It is not the stat-set id indexed by `UI/SetItem.bin`; `set_id` remains a JSON compatibility alias |
| `0x148` | `bool8` | `expires` | `[OUT-OF-SCOPE]` | Expiration flag |
| `0x14A` | `u16` | `min_level` | `[CONFIRMED]` | Minimum level requirement (`Level`) |
| `0x14C` | `u32` | `equipment_slot_mask` | `[CONFIRMED]` | Stored equipment slot mask. The traced client lookup maps bits `2..=15` to slots `2..=15`, and the client checks it separately from the class requirement. Real tables also contain single-bit masks for bits 0, 1, and 16. The full u32 is preserved; `class_bitmask` remains the CLI alias. |
| `0x150` | `u32` | `duration` | `[OUT-OF-SCOPE]` | Duration field |
| `0x166` | `u16` | `atk_fis` | `[CONFIRMED]` | Physical attack (`ATKFis`) |
| `0x168` | `u16` | `def_fis` | `[CONFIRMED]` | Physical defense (`DefFis`) |
| `0x16A` | `u16` | `mag_atk` | `[CONFIRMED]` | Magic attack (`MagATK`) |
| `0x16C` | `u16` | `def_mag` | `[CONFIRMED]` | Magic defense (`DefMag`) |
| `0x174` | `u16` | `hp` | `[CONFIRMED]` | Health bonus |
| `0x176` | `u16` | `mp` | `[CONFIRMED]` | Mana bonus |
| `0x186` | `u8` | `rarity` | `[OUT-OF-SCOPE]` | Server-side item grade/rarity tier (`TypeItem`) |
| `0x189` | `u8` | `trade_type` | `[OUT-OF-SCOPE]` | Trade restriction (`TypeTrade`) |
| `0x196` | `u16` | `durability` | `[CONFIRMED]` | Maximum durability |
| `0x19C..0x1A0` | `[u16; 3]` | `effects` | `[CONFIRMED]` | Bonus effect IDs (`EF`) |
| `0x1A2..0x1A6` | `[u16; 3]` | `effect_values` | `[CONFIRMED]` | Bonus effect magnitudes (`EFV`) |
| `0x1A8` | `bool8` | `change` | `[OUT-OF-SCOPE]` | Appearance-change flag |
| `0x1A9` | `bool8` | `reduction` | `[OUT-OF-SCOPE]` | Reduction flag |
| `0x1AA` | `bool8` | `fortification` | `[OUT-OF-SCOPE]` | Fortification flag |
| `0x1AB` | `u8` | `rank` | `[OUT-OF-SCOPE]` | Server-side item rank tier |
| `0x1B0` | `u16` | `max_level` | `[CONFIRMED]` | Maximum level cap |
| `0x1B8` | `u16` | `type_price_item` | `[OUT-OF-SCOPE]` | Alternative price type |
| `0x1BA` | `u16` | `type_price_item_value` | `[OUT-OF-SCOPE]` | Alternative price value |
| `0x1CC` | `u16` | `can_sealed` | `[OUT-OF-SCOPE]` | Sealing flag |

**Equipment slots.** Two client checks test a single bit in the stored word.
The item comparison tooltip gives an independent mapping from bits to slots.
It compares the entire word with successive powers of two from `0x0004` to
`0x8000`. On an exact match, it uses the corresponding slot (2 through 15)
to look up the equipped item. The class check reads `0x12C` separately.
Real tables also contain single-bit masks for bits 1 and 16; their
individual client uses were not traced.

Across three tables with 464-byte records, all 11,157 exported items of
types 2 through 5 with a nonzero class requirement had exactly bit
`item_type` set. Each sample also had three groups of model records sharing
a nonzero `skin_index`. In each group, types 0, 1 and 2 all carried mask 1
(slot 0). Types 50 and 52 both carried `0x8000` (slot 15). Read the full
word directly. The exporter preserves zero and multi-bit values without
inferring a slot from the item type.

**Naming note**: client-confirmed names (`skin_index` at `0x12E`, `buy_price`/`sell_price` at `0x124`/`0x128`, `max_stack` at `0x142`) are kept for the client-side converters. The server record definition uses different labels for some of the same bytes (`MeshIDEquip` at `0x130`, `SellPrince` at `0x124`, `Null_0` at `0x128`, `Unk_1` at `0x142`). Bytes not listed above are padding or unidentified fields in the 464 B record.

---

### 4.2 `Ani/BoneAniList.bin` (`bone_ani_list`)

- **Container**: Raw (`cipher = "none"`, `checksum = "none"`).
- **Record size**: `22,728` B per skeleton slot `[CONFIRMED]`.
- **Capacity**: `skeleton_capacity` from profile (`260` in modern profiles, `160` in earlier profiles). Files may carry trailing bytes (`tail_bytes`, observed `8,840` B on `260`-slot clients) recorded in the JSON envelope.

| Offset | Type | JSON Field | Status | Notes |
| :--- | :--- | :--- | :--- | :--- |
| `0x000` | `char[128]` | `skeleton_name` | `[CONFIRMED]` | Skeleton identifier / prefix (e.g. player class or mob family) |
| `0x080` | `i32` | `bone_count` | `[CONFIRMED]` | Number of bones in the skeleton |
| `0x084` | `i32` | `part_count` | `[CONFIRMED]` | Number of attachable mesh part categories (checked with `bone_count` during `.msh` loading) |
| `0x088` | `i32` | `reserved_ptr_0x88` | `[CONFIRMED-UNUSED]` | Runtime `.bon` buffer pointer slot (overwritten with heap pointer at load time) |
| `0x08C` | `[i32; 8]` | `part_counts_preview` | `[CONFIRMED]` | First 8 u32 words of the per-skeleton header; word 0 is the `.an2` clip count and following words are per-animation header data, not per-part counts |
| `0x4AC` | `u32` | `speed_override_0x4ac` | `[CONFIRMED]` | Metadata dword. In the five inspected client builds the record field is read only as a zero/nonzero action-timing flag: a nonzero value scales a computed timer by `0.6` for the parameter range `5..=8`. It is not a numeric `ms_per_subframe` value; the historical field name is kept for JSON compatibility |

---

### 4.3 `Ani/AniTable.bin` (`ani_table`)

- **Container**: Raw. File size must be a multiple of `skeleton_capacity * 14`; `slots_per_skeleton` is derived as `file_size / (skeleton_capacity * 14)` `[CONFIRMED]`.
- **Version difference**: observed slot counts include `1,740` in `header12_suffix6_sl304` and `1,520`–`1,540` in `header12_suffix11_sl72`; the profile value is only a hint.

| Offset | Type | JSON Field | Status | Notes |
| :--- | :--- | :--- | :--- | :--- |
| `0x00` | `u16` | `action_id` | `[CONFIRMED]` | Animation clip / action index passed to the animation controller |
| `0x02` | `i16` | `sound_id` | `[CONFIRMED]` | Associated sound effect ID passed to the audio trigger |
| `0x04` | `u8` | `flag` | `[CONFIRMED]` | Client displacement/knockback scalar (real values `0`, `20`, `30`), not a loop flag; the JSON name is historical |
| `0x05` | `char[9]` | `an2_name` | `[CONFIRMED]` | Animation clip stem (without `.an2`, or `"0"` placeholder) |

---

### 4.4 `Ani/ValidIndex.bin` (`valid_index`)

- **Container**: Raw. Exact file size `skeleton_capacity * 256 * 4` `[CONFIRMED]`.
- **Layout**: `256` little-endian `i32` entries per skeleton; non-zero entries are exported per active skeleton (`records[].valid_indices`).

---

### 4.5 `Objects/MeshList.bin` (`mesh_list`) & `Objects/LODList.bin` (`lod_list`)

- **Container**: Raw. Fixed `96`-byte records (`15,000` slots observed in both clients) `[CONFIRMED]`.

| Offset | Type | JSON Field | Status | Notes |
| :--- | :--- | :--- | :--- | :--- |
| `0x00` | `u32` | `object_type` | `[CONFIRMED]` | Mesh category / type integer |
| `0x04` | `char[64]` | `path` | `[CONFIRMED]` | Relative path to static `.MS3` prop/effect mesh (trailing 28 bytes at `0x44..0x60` are string buffer padding `[CONFIRMED-UNUSED]`) |

---

### 4.6 `Texture/MeshTextureList.bin` (`mesh_texture_list`)

- **Container**: Raw. Fixed `260`-byte records (`7,000` slots observed in both clients) `[CONFIRMED]`.

| Offset | Type | JSON Field | Status | Notes |
| :--- | :--- | :--- | :--- | :--- |
| `0x00` | `char[260]` | `path` | `[CONFIRMED]` | Null-terminated relative path to `.jit` texture |

---

### 4.7 `SkillData<suffix>.bin` (`skill_data`)

- **Container**: `header_len` (`0` or `12`), `cipher = "bin_key_2"`, `checksum = "sum32"`, `checksum_start_k = 72` (`0x48`); confirmed on the BR `SkillData6.bin` and TK `SkillData11.bin` checksums.
- **Record size**: `720` B (`12,000` slots observed in both clients) `[CONFIRMED]`.
- **Layout source**: cross-checked byte-for-byte against the game's `T_SkillData` record definition (`Src/Data/FilesData.pas`, 720 B) and the client tables.

| Offset | Type | JSON Field | Status | Notes |
| :--- | :--- | :--- | :--- | :--- |
| `0x000` | `u32` | `buff_group` | `[CONFIRMED]` | `Index` in the server struct; buff group shared by all ranks |
| `0x004` | `u32` | `required_level` | `[CONFIRMED]` | Character level required (`MinLevel`) |
| `0x008` | `u32` | `max_level` | `[CONFIRMED]` | Maximum skill rank |
| `0x00C` | `u32` | `level` | `[CONFIRMED]` | Current skill rank |
| `0x010` | `u32` | `skill_group_0x10` | `[CONFIRMED]` | Skill group/type integer checked by client skill dispatch (`Classification`) |
| `0x014` | `char[64]` | `name` | `[CONFIRMED]` | Primary skill name (`NameEnglish` in the server struct) |
| `0x054` | `char[64]` | `name_alt` | `[CONFIRMED]` | Secondary/alternate skill name (`Name`; Portuguese) |
| `0x094` | `i32` | `learn_skill_point` | `[CONFIRMED]` | Skill points required (`SkillPoints`) |
| `0x098` | `i32` | `learn_price` | `[CONFIRMED]` | Gold cost to learn (`LearnCosts`) |
| `0x09C` | `i32` | `class_id` | `[CONFIRMED]` | Owning class ID (`Classe`) |
| `0x0A0` | `u32` | `item_id` | `[CONFIRMED]` | ItemList index (0..30999) shown in the skill tooltip; paired with `item_value` (client formats an ItemList entry in the tooltip, e.g. Time of Experience/War skills) |
| `0x0A4` | `u32` | `item_value` | `[CONFIRMED]` | Numeric argument paired with `item_id` when formatting the tooltip line |
| `0x0A8` | `u32` | `skill_mode` | `[CONFIRMED]` | Client behavior selector: `0` normal, `4` channeled skill (the action bar repeats the attack packet every `projectile_speed` ms while the key is held; all 80 Darkness Swarm / Storm ranks), `5` timed event skills (Time of Experience / Time of War) |
| `0x0AC` | `i32` | `mp_cost` | `[CONFIRMED]` | Mana cost (`MP`) |
| `0x0B0` | `u32` | `facion_cost` | `[OUT-OF-SCOPE]` | Faction cost (`Facion`) |
| `0x0B4` | `u32` | `pre_cooldown` | `[OUT-OF-SCOPE]` | Pre-cooldown (`PreCooldown`) |
| `0x0B8` | `i32` | `cooldown_ms` | `[CONFIRMED]` | Cooldown duration (`Cooldown`) |
| `0x0BC` | `u32` | `cooldown_type` | `[OUT-OF-SCOPE]` | Cooldown type |
| `0x0C0` | `u32` | `target_type` | `[OUT-OF-SCOPE]` | Target type |
| `0x0C4` | `u32` | `unique_type` | `[OUT-OF-SCOPE]` | Unique type |
| `0x0C8` | `u32` | `max_targets` | `[OUT-OF-SCOPE]` | Maximum targets |
| `0x0CC` | `u32` | `cast_range`, `unknown_0xcc` | `[CONFIRMED]` | Stored casting distance (CSV `Range`). The client can adjust this for weapon reach or target type. |
| `0x0D0` | `u32` | `area_radius`, `range` | `[CONFIRMED]` | CSV `damageRange`. Extent of the affected area, distinct from the casting distance at 0xCC. The client also uses `+0xD0 + 1` as the lower distance bound for target type 14. |
| `0x0D4` | `u32` | `raw_success_rate`, `damage_range` | `[CONFIRMED]` | CSV `Success Rate`. Keep the raw value, including 255. No direct read in the inspected client decompilation. |
| `0x0D8` | `u32` | `aggressive_flag`, `success_rate` | `[CONFIRMED]` | CSV `aggressive`. Observed values are 0 and 1; the client reads it as a boolean flag. |
| `0x0DC` | `u32` | `aggressive` | `[CONFIRMED]` | Historical key for the CSV `attribute` column. Use `aggressive_flag` for the preceding word. No direct read in the inspected client decompilation. |
| `0x0E0` | `u32` | `buff_debuff` | `[OUT-OF-SCOPE]` | Buff/debuff kind (`BuffDebuff`) |
| `0x0E4` | `i32` | `attribute` | `[CONFIRMED]` | Historical key for the signed CSV `Aggro Value` column. No direct read in the inspected client decompilation. |
| `0x0E8` | `u32` | — | `[CONFIRMED-UNUSED]` | Not exported; binary word `reserved_0xe8`, first dword of `Unk_2`; never read by the client |
| `0x0EC..0x0F4` | `[u32; 3]` | `instant_effect_ids` | `[CONFIRMED]` | Instant effect types in slot order (`I1Type`, `I2Type`, `I3Type`). The client reads only the first type (0xEC) in its skill-eligibility gate; 0xF0 and 0xF4 are loaded and hashed with the table but never read by the client. |
| `0x0F8..0x100` | `[u32; 3]` | `instant_effect_values` | `[CONFIRMED]` | Raw values in the same slot order (`I1Value`, `I2Value`, `I3Value`). The client does not read 0x100; `damage` and `additional_damage` are the first two values. |
| `0x104..0x110` | `[i32; 4]` | `effect_ids` | `[CONFIRMED]` | Skill effect IDs (`EF`) |
| `0x114..0x120` | `[i32; 4]` | `effect_values` | `[CONFIRMED]` | Skill effect values (`EFV`) |
| `0x124` | `u32` | `duration` | `[CONFIRMED]` | Duration |
| `0x128..0x130` | `[u32; 3]` | `passive_effect_ids` | `[CONFIRMED]` | Passive effect IDs (`EFP0..2`) |
| `0x134..0x13C` | `[i32; 3]` | `passive_effect_values` | `[CONFIRMED]` | Passive effect values (`EFVP0..2`) |
| `0x140` | `i32` | `cast_time_ms` | `[CONFIRMED]` | Cast time (`CastTime`) |
| `0x144` | `i32` | `impact_delay_ms` | `[OUT-OF-SCOPE]` | First dword of `Unk_6`; added to the cast/effect timing (client uses `cast_time + impact_delay` as an effect timer) |
| `0x148` | `i32` | `projectile_speed` | `[OUT-OF-SCOPE]` | Second dword of `Unk_6`; projectile travel speed and, for channeled skills (`skill_mode == 4`), the repeat interval in milliseconds |
| `0x14C` | `u32` | `action_id` | `[CONFIRMED]` | Third dword of `Unk_6`; caster action/motion id passed to the client actor helper when the skill starts (0 = none) |
| `0x150` | `u32` | `action_mode` | `[CONFIRMED]` | Fourth dword of `Unk_6`; mode checked by the client for 0/3/4/5/6 (Basic attack 0, Darkness Swarm 2, Chaos Blaze 3) |
| `0x154` | `u32` | `action_id_2` | `[CONFIRMED]` | Fifth dword of `Unk_6`; secondary caster action/motion id (5 on every basic attack; 48 on Darkness Swarm) |
| `0x158` | `u32` | `self_animation` | `[OUT-OF-SCOPE]` | Self animation |
| `0x15C` | `u32` | `target_animation` | `[OUT-OF-SCOPE]` | Target animation |
| `0x160` | `u32` | `cast_effect_id` | `[CONFIRMED]` | `Unk_7`; visual effect id played on the caster when the skill starts and stopped when it is cancelled (Darkness Swarm 570, Chaos Blaze 562) |
| `0x164` | `i32` | `effect_id` | `[OUT-OF-SCOPE]` | `Anim` in the server struct; visual effect id used by the delayed-hit branch |
| `0x168` | `i32` | `target_effect_id` | `[OUT-OF-SCOPE]` | First dword of `Unk_8`; visual effect id played on the hit via the target effect helper (Darkness Swarm 572, Chaos Blaze 538) |
| `0x16C` | `u32` | `effect_id_2` | `[CONFIRMED]` | Second dword of `Unk_8`; visual effect id used by the special target-type / model paths (0 = unused) |
| `0x170` | `u32` | `effect_id_3` | `[CONFIRMED]` | Third dword of `Unk_8`; visual effect id played by the final branch of the skill handler (0 = unused) |
| `0x174` | `u32` | `sound_id` | `[CONFIRMED]` | Fourth dword of `Unk_8`; FSOUND sample id played on skill use (Darkness Swarm 1603, Chaos Blaze 1602) |
| `0x178` | `u32` | `sound_id_2` | `[CONFIRMED]` | Fifth dword of `Unk_8`; FSOUND sample id played with the `effect_id` hit |
| `0x17C` | `u32` | `sound_id_3` | `[CONFIRMED]` | Sixth dword of `Unk_8`; FSOUND sample id played with the `target_effect_id` hit |
| `0x180` | `u32` | `sound_mode` | `[CONFIRMED]` | Seventh dword of `Unk_8`: `0` allows a random sound variant, `1` = single sound, `2` = other client mode |
| `0x184` | `[u32; 4]` | `sound_variant_ids` | `[CONFIRMED]` | Eighth through eleventh dwords of `Unk_8`; four random sound variant ids selected when `sound_mode == 0` |
| `0x194` | `u32` | `model_state_id` | `[CONFIRMED]` | Twelfth dword of `Unk_8`; written to the actor model state helper as value + 0x3D (0 = none) |
| `0x198` | `i32` | `buff_effect_id` | `[OUT-OF-SCOPE]` | Thirteenth dword of `Unk_8`; persistent/buff visual effect id played and stopped by the effect system |
| `0x19C` | `u32` | `cursor_texture_id`, `special_effect_id` | `[CONFIRMED]` | CSV `Cursor`. Nonzero values index `EffectTextureList.bin`. The client uses this field for ground targeting. |
| `0x1A0` | `u32` | — | `[CONFIRMED-UNUSED]` | Not exported; binary word `reserved_0x1a0`, fifteenth dword of `Unk_8`; never read by the client |
| `0x1A4` | `u32` | `camera_shake` | `[CONFIRMED]` | Sixteenth dword of `Unk_8`; camera shake amplitude encoded as two decimal digits: units = X, tens = Y (`0` = no shake) |
| `0x1A8` | `u32` | `camera_shake_duration_ms` | `[CONFIRMED]` | Seventeenth dword of `Unk_8`; camera shake duration in milliseconds (client defaults to 200 when 0) |
| `0x1AC` | `char[288]` | `description` | `[CONFIRMED]` | Skill tooltip text; shorter records carry the tail that fits (244 B on 672 B records, 256 B on 684 B records, 288 B on 716/720 B records) |
| `0x2CC` | `u32` | `last_stand` | `[CONFIRMED]` | `UnkNew`; set to 1 only on the 16 Last Stand skills and checked by the client skill-usable gate. Present only in 720 B records; shorter records yield `0` |

#### Instant slots and targeting fields

The binary groups the three types together, followed by the three values. Pair
`instant_effect_ids[i]` with `instant_effect_values[i]`. Keep repeated IDs, zeros
and values with no corresponding type. The four `effect_ids` at `0x104` form a
separate group. The export retains eight older keys for compatibility.

| Existing key | Same value in the expanded record |
|---|---|
| `condition_effect_id` | `instant_effect_ids[0]` |
| `damage` | `instant_effect_values[0]` |
| `additional_damage` | `instant_effect_values[1]` |
| `unknown_0xcc` | `cast_range` |
| `range` | `area_radius` |
| `damage_range` | `raw_success_rate` |
| `success_rate` | `aggressive_flag` |
| `special_effect_id` | `cursor_texture_id` |

The instant-effect names come from the shipped CSV. In the inspected client
decompilation only `+0xEC` is read in the skill-eligibility gate; `+0xF0`, `+0xF4`
and `+0x100` are loaded and hashed with the table but have no client read. The same
decompilation has no direct read of `+0xD4`, `+0xDC` or `+0xE4`. In contrast, `+0xD8`
is the boolean flag the client checks, and `+0xD0` also provides the lower distance
bound (`+0xD0 + 1`) for target type 14.

[CONFIRMED] Three tables with 720-byte records yielded 21,393 named rows. The second and
third type slots were nonzero in 5,231 and 1,597 rows respectively. Sixteen
rows had a zero second type and a nonzero second value. All 724 nonzero
cursor references resolved to texture paths in the corresponding lists.

[CONFIRMED] A shipped CSV and the first table share 6,224 row IDs. The CSV
interleaves type and value columns. All 337 rows with a nonzero `I3Type` had
a nonzero word at offset 244. The nonzero `I3Value` matched offset 256 in 290
of those rows. The CSV and the binary differ in some rows.

| CSV column | Byte offset | Exact matches | Matches for nonzero CSV values |
|---|---:|---:|---:|
| `Range` | 204 | 6,206 | 4,353 / 4,371 |
| `damageRange` | 208 | 6,206 | 1,739 / 1,739 |
| `Success Rate` | 212 | 6,197 | 1,017 / 1,044 |
| `aggressive` | 216 | 6,224 | 3,523 / 3,523 |
| `attribute` | 220 | 6,208 | 6,140 / 6,156 |
| `Aggro Value` | 228 | 6,190 | 2,291 / 2,325 |
| `Cursor` | 412 | 6,224 | 186 / 186 |

[CONFIRMED] Across all 21,393 named rows, offset 216 held only 0 or 1.
Offset 212 held 255 in 44 rows. The parser preserves both words as stored.

[UNKNOWN] The meaning of 255 and any skill-specific probability rules remain
unverified. Do not assume a universal percentage or clamp the value to 100.

[UNKNOWN] The exported instant words preserve all 32 bits. The samples do
not establish signedness for every effect or how each client uses every slot.

---

### 4.8 `SL.bin` (`sl`)

- **Container**: `header_len = 0`, `cipher = "mod5"`, `checksum = "none"` `[CONFIRMED]`.
- **Record size (version-dependent)**: `304` B (`name` = 256 B) in `header12_suffix6_sl304` vs `72` B (`name` = 24 B) in `header12_suffix11_sl72` and earlier profiles (`224` slots = `7` groups x `32` channels).

| Offset | Type | JSON Field | Status | Notes |
| :--- | :--- | :--- | :--- | :--- |
| `0x00` | `char[32]` | `ip` | `[CONFIRMED]` | Server IP string |
| `0x20` | `[u8; 4]` | `ip_bin` | `[CONFIRMED]` | Raw IPv4 octets |
| `0x24` | `char[record_size - 48]` | `name` | `[CONFIRMED]` | Channel/server display name |
| `record_size - 12` | `i32` | `status` | `[CONFIRMED]` | Channel status/load; `-1` = no data in the static image, refreshed by the client from the server status feed |
| `record_size - 8` | `i32` | `nation_id` | `[CONFIRMED]` | Nation identifier (1..5; 0 = none) |
| `record_size - 4` | `i32` | `channel_type` | `[CONFIRMED]` | Channel selector printed by the client's SLInfo as "Channel". Values are variant-specific: the Brazilian 304-byte `SL.bin` stores `1` on both PvE rows, while the 72-byte table used by client-perf stores `0` on every active row including PvE. It is not a PvE channel number. |

---

### 4.9 `UI/MobPos.bin` (`mob_pos`)

- **Container**: Raw. Fixed `416`-byte records (`4,096` slots observed in both clients) `[CONFIRMED]`.

| Offset | Type | JSON Field | Status | Notes |
| :--- | :--- | :--- | :--- | :--- |
| `0x00` | `u32` | `mob_id` | `[CONFIRMED]` | Monster template ID |
| `0x04` | `char[12]` | `code` | `[CONFIRMED]` | Map/zone code string |
| `0x10` | `50 x (u32, u32)` | `positions` | `[CONFIRMED]` | Up to 50 `(x, y)` minimap spawn coordinates (non-zero pairs exported) |

---

### 4.10 `UI/npcpos.bin` (`npc_pos`)

- **Container**: Raw. 4-byte `u32` `declared_count` header followed by fixed `12`-byte records (`2,048` slots observed in both clients) `[CONFIRMED]`.

| Offset (in record) | Type | JSON Field | Status | Notes |
| :--- | :--- | :--- | :--- | :--- |
| `0x00` | `u32` | `npc_id` | `[CONFIRMED]` | NPC template ID |
| `0x04` | `u32` | `x` | `[CONFIRMED]` | Map X coordinate |
| `0x08` | `u32` | `y` | `[CONFIRMED]` | Map Y coordinate |

---

### 4.11 `Effect/An2Info.bin` (`an2_info`)

- **Container**: Raw. 4-byte `u32` `count` header followed by `count` fixed-size records whose stride is self-describing: `record_size = (file_size - 4) / count` `[CONFIRMED]`.
- **Version difference**: `record_size` is `3,520` B in `header12_suffix6_sl304` (`3,210` records) vs `2,920` B in `header12_suffix11_sl72` (`3,163` records).

| Offset | Type | JSON Field | Status | Notes |
| :--- | :--- | :--- | :--- | :--- |
| `0x00` | `char[64]` | `an2_path` | `[CONFIRMED]` | Animation/effect `.an2` path or stem |
| `0x40` | `[i32; 4]` | `trigger_params_preview` | `[CONFIRMED]` | First 4 `i32` effect/sound trigger header values for this animation clip |

---

## 5. Cross-Reference Semantics & Observed Orphans `[CONFIRMED]`

Running `aika-convert table all --check-refs` validates four cross-reference relationships and reports orphans honestly rather than hiding them:

1. **`ItemList.texture_id -> Texture/MeshTextureList.bin`**: `22/22` IDs fall within active `MeshTextureList` indices in both clients, though character equipment textures are likewise resolved by `<client>/Texture/` naming patterns (`<skel><part><mesh><tex>.jit`) rather than `MeshTextureList.bin`.
2. **`Objects/MeshList.bin -> <client>/*.MS3` on disk**: `2,769/3,081` (`312` missing) in `header12_suffix6_sl304` and `2,761/3,079` (`318` missing) in `header12_suffix11_sl72` — removed `.MS3` prop paths remain registered in `MeshList.bin`.
3. **`Texture/MeshTextureList.bin -> <client>/*.jit` on disk**: `6,872/6,872` (`0` missing) in `header12_suffix6_sl304` and `6,556/6,584` (`28` missing) in `header12_suffix11_sl72`.
4. **`Ani/AniTable.bin -> <client>/Ani/*.an2` on disk**: `3,144/25,644` (`22,500` unresolved) in `header12_suffix6_sl304` and `3,104/25,558` (`22,454` unresolved) in `header12_suffix11_sl72`. Most unresolved entries are either `"0"` placeholder stems or clips packed inside `Ani/An2Chunk.bin` rather than loose `.an2` files.

A previous check compared `ItemList.skin_index` with `Objects/MeshList.bin`: only `16/110` (`header12_suffix6_sl304`) and `16/109` (`header12_suffix11_sl72`) values overlapped. The skin index selects a character/equipment skin, whereas `Objects/MeshList.bin` indexes static world/effect `.MS3` props. The overlap is coincidental, and `--check-refs` no longer performs that comparison.
