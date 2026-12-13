# UI Assets, Icons, Strings & Audio Inventory (`UI/*`, `Sound/*`, `Shader/*`, `BGM/*`)

## 1. Item Icon Atlases (`UI/ItemIcons01..12.jit`) `[CONFIRMED]`

- Twelve `1024 × 1024` `.jit` atlases (`JT35` / `JT20`).
- Each atlas contains a **`24 × 24` grid of `42 × 42` px icons** (`576` icons per atlas, leaving a 16 px margin on the right and bottom edges: `24 × 42 = 1008`).
- `ItemList` `icon_id` (`1..6769`) maps linearly across the 12 atlases:
  - `atlas_number = (icon_id / 576) + 1`
  - `slot = icon_id % 576`, `col = slot % 24`, `row = slot / 24`, `rect = (col * 42, row * 42, 42, 42)`.
- **Coverage**: **`17,325 / 17,325` (`100.0%` of items with `icon_id > 0`**, `91.6%` of all `18,921` items) in Client A; **`15,978 / 15,978` (`100.0%`**, `89.8%` of `17,792` items) in Client B.

## 2. String Tables & UI `.dat` Files `[CONFIRMED]`

- **`UI/strdef<suffix>.bin`** (`396,288` B): `3,096 × 128 B` CP1252 null-terminated strings (`2,565` active in Client A, `2,559` in Client B). Exported verbatim to `strdef.json` without translation.
- **`UI/UITextureList.bin`** (`66,560` B): `256 × 260 B` (`MAX_PATH`) UI texture references (`169` active in A, `166` in B).
- **`UI/CharInfo01..06.dat`, `UI/Story.dat`**: CP1252 text lines prefixed with 6-digit hex RGB colors (`RRGGBB text`).
- **`UI/YPoint.dat` & `UI/YPointL.dat`**: `u32 count` + `count × 12 B` `(i32, i32, i32)` world-map waypoint nodes and links.

## 3. UI Scene Layouts (`UI/LoginScene*.bin`, `SelCharScene*.bin`, `FieldScene*.bin`) `[CONFIRMED]`

Tagged binary widget stream where each widget starts with 9 `i32` header fields:
`(widget_type, id, parent_id, texture_id, x, y, width, height, color_argb)`.

Confirmed exact widget sizes:
- `type 1` (Panel / Window): `48` B
- `type 4` (Button): `176` B (`string_id` into `strdef*.bin` at `+0x24`)
- `type 15` (EditBox / TextInput): `188` B

## 4. Pending M3 Items Resolved (Armor & `.msh` Flags)

- **Player armor / equipment resolution `[CONFIRMED]`**: Player armor (`item_type ∈ {2, 3, 4, 5}`) maps `class_mask` `1..=59` → `CH{(class_mask / 10) + 1:02}` (all 3 tiers) and `item_type` → slots `03` (Helm), `04` (Armor), `07` (Gloves), `08` (Boots) with `mesh_id_variant` → `Mesh/CH{class:02}{slot:02}{variant:02}01.msh`. Coverage is **`3,837 / 3,957` (`96.97%`)** on `header12_suffix6_sl304` and **`3,420 / 3,585` (`95.40%`)** on `header12_suffix11_sl72` — **`100%`** of all armor items that ship a `.msh` file on disk (the `120` remaining in `header12_suffix6_sl304` are `6` intentionally invisible `mv = 99` helms, `48` unshipped `mv = 37/38` sets, and `66` dev placeholders). See [character.md](character.md).
- **`.msh` `trailing_flags` (`[u8; 2]`) & `reserved_0x04` `[CONFIRMED]`**: `reserved_0x04` is read and discarded by the client (`[CONFIRMED-UNUSED]`). For `trailing_flags = (t0, t1)`: `t0 != 0` sets `D3DRS_CULLMODE = D3DCULL_NONE` (`double_sided`), and `t1` selects `render_blend_mode` (`0` = opaque, `1`/`10` = alpha-test+blend, `3` = translucent fade, `5` = additive). Both are exported directly into glTF `doubleSided` and `alphaMode` by `aika-convert` (see [msh.md](msh.md)).

## 5. Audio & Shader Inventory (`Sound/`, `BGM/`, `Shader/`) `[CONFIRMED]`

- `Sound/*.bin` (`2,325` files, `87.7 MiB`): `2,259` raw MP3 streams + `56` raw WAV (`RIFF`) files renamed to `.bin` + `10` non-audio metadata `.bin` files. `aika-convert audio` extracts/renames them without transcoding.
- `BGM/`: `51` standard `.mp3` tracks (`105.4 MiB`) + `1` `.bin`.
- `Shader/*.bin` (`65` files): compiled Direct3D 9 shader bytecode (`ps_1_1` `0xFFFF0101` / `vs_1_1` `0xFFFE0101`).
