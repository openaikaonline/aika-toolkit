# UI Assets, Icons, Strings & Audio Inventory (`UI/*`, `Sound/*`, `Shader/*`, `BGM/*`)

This guide covers UI atlases, strings, scene previews, and the audio inventory. Scene widget discovery can fall back to a partial scan, so a preview is not proof of a complete layout.

## 1. Item Icon Atlases (`UI/ItemIcons01..12.jit`) `[CONFIRMED]`

- Twelve `1024 × 1024` `.jit` atlases (`JT35` / `JT20`).
- Each atlas contains a **`24 × 24` grid of `42 × 42` px icons** (`576` icons per atlas, leaving a 16 px margin on the right and bottom edges: `24 × 42 = 1008`).
- `ItemList` `icon_id` (`1..6769`) maps linearly across the 12 atlases:
  - `atlas_number = (icon_id / 576) + 1`
  - `slot = icon_id % 576`, `col = slot % 24`, `row = slot / 24`, `rect = (col * 42, row * 42, 42, 42)`.
- Formula quirk: `icon_id % 576 == 0` maps to slot `0` of the next atlas, so icon `1` starts at slot `1` and slot `0` of atlas 1 is unused. Observed IDs never map beyond atlas 12 (Client B maximum `6,683`).
- **Coverage**: **`17,325 / 17,325` (`100.0%` of items with `icon_id > 0`**, `91.6%` of all `18,921` items) in Client A; **`15,978 / 15,978` (`100.0%`**, `89.8%` of `17,792` items) in Client B.

## 2. String Tables & UI `.dat` Files `[CONFIRMED]`

- **`UI/strdef<suffix>.bin`** (`396,288` B): `3,096 × 128 B` CP1252 null-terminated strings (`2,565` active in Client A, `2,559` in Client B). Exported verbatim to `strdef.json` without translation.
- **`UI/UITextureList.bin`** (`66,560` B): `256 × 260 B` (`MAX_PATH`) UI texture references (`169` active in A, `166` in B).
- **`UI/CharInfo01..06.dat`, `UI/Story.dat`**: CP1252 text lines prefixed with 6-digit hex RGB colors followed by a single space (`RRGGBB text`). The client creates an entry only when the 6-digit hex prefix and the space at byte 6 are present; other lines are ignored rather than given a default color. `Story.dat` includes an empty `AAAAAA` line. Both files exist in both clients.
- **`UI/YPoint.dat` & `UI/YPointL.dat`**: `u32 count` + `count × 12 B` `(i32, i32, i32)` world-map waypoint nodes and links (`453` and `614` entries in the reference client).

## 3. UI Scene Layouts (`UI/LoginScene*.bin`, `SelCharScene*.bin`, `FieldScene*.bin`) `[CONFIRMED]`

Tagged binary widget stream where each widget starts with 9 `i32` header fields:
`(widget_type, id, parent_id, texture_id, x, y, width, height, color_argb)`.

Confirmed exact widget sizes:

- `type 1` (Panel / Window): `48` B
- `type 4` (Button): `176` B (`string_id` into `strdef*.bin` at `+0x24`)
- `type 15` (EditBox / TextInput): `188` B

Only these types have confirmed fixed sizes. The scene streams also contain type `3` widgets whose size is not documented; most files start with that type, fail an exact parse, and fall back to a 4-byte scan.

## 4. Character Equipment & Skinned Mesh Flag Notes

- **Player armor / equipment resolution `[CONFIRMED]`**: Player armor (`item_type ∈ {2, 3, 4, 5}`) maps `class_requirement` `1..=59` → `CH{(class_requirement / 10) + 1:02}` (all 3 tiers) and `item_type` → slots `03` (Helm), `04` (Armor), `07` (Gloves), `08` (Boots) with `mesh_id_variant` → `Mesh/CH{class:02}{slot:02}{variant:02}01.msh`. The `3,837 / 3,957` (`96.97%`) and `3,420 / 3,585` (`95.40%`) figures cover items with `mesh_id_variant != 0` (plus 3 `type = 2` items with `skin_index > 0`) — **`100%`** of that subset that ships a `.msh` file (the `120` remaining in `header12_suffix6_sl304` are `6` intentionally invisible `mv = 99` helms, `48` unshipped `mv = 37/38` sets, and `66` dev placeholders). The full `item_type` 2..5 sets measure `4,017 / 4,197` (`95.71%`) and `3,636 / 3,873` (`93.88%`). See [CHARACTER.md](CHARACTER.md).
- **`.msh` `trailing_flags` (`[u8; 2]`) & `reserved_0x04` `[CONFIRMED]`**: `reserved_0x04` is read and discarded by the client (`[CONFIRMED-UNUSED]`). For `trailing_flags = (t0, t1)`: `t0 != 0` sets `D3DRS_CULLMODE = D3DCULL_NONE` (`double_sided`), and `t1` selects `render_blend_mode` (`0` = opaque, `1`/`10` = alpha-test+blend, `3` = translucent fade, `5` = additive; `t1 = 2` occurs in 333 files but is not yet characterized `[HYPOTHESIS]`). `aika-convert` applies `t0` to glTF `doubleSided` for all parts and applies `t1` to `alphaMode` only to cutout parts (face/hair parts and names starting with `GR`, `FL`, `TR`, `GT`, `EF`, or `BX`); other textured parts are exported opaque (see [MSH.md](MSH.md)).

## 5. Audio & Shader Inventory (`Sound/`, `BGM/`, `Shader/`) `[CONFIRMED]`

- `Sound/*.bin`: Client A has `2,325` files (`87.74 MiB`: `2,259` MP3 + `56` WAV + `10` non-audio metadata); Client B has `2,436` files (`103.48 MiB`: `2,365` MP3 + `57` WAV + `14` metadata). `aika-convert audio` extracts/renames them without transcoding.
- `BGM/`: Client A has `51` `.mp3` tracks (`105.38 MiB`) + `1` `.bin`; Client B has `47` `.mp3` tracks (`103.1 MiB`) + `1` `.bin`.
- `Shader/*.bin` (`65` files): compiled Direct3D 9 shader bytecode (`ps_1_1` `0xFFFF0101` / `vs_1_1` `0xFFFE0101`).
