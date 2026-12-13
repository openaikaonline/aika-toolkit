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

- **Player armor / equipment resolution**: In M3, checking only `ItemList.mesh_id_equip` (`890` items) gave `54.5%` coverage. Player armor and class gear actually key off **`ItemList.mesh_id_variant`** (`1..99`) combined with `class_mask` (`CH01..CH06`) and equipment slot (`01..11`) -> `Mesh/CH{class:02}{slot:02}{variant:02}01.msh`, raising coverage to **`4,912 / 5,040` (`97.5%`)** `[CONFIRMED]`. The remaining `2.5%` (`128` items) are unshipped/deprecated event variants or costume slots with no `.msh` file on disk.
- **`.msh` `trailing_flags` (`[u8; 2]`) & `unk_0x04`**: Across all `5,937` `.msh` files, `unk_0x04` is `0` in `98.5%` of files (and `73`/`74`/`93` in a small subset of accessories `[UNKNOWN]`). For `trailing_flags = (t0, t1)`: `(1, 1)` and `(1, 2)` occur almost exclusively on `JT33` (DXT3 explicit-alpha) meshes (`100:2` and `87:0` vs `JT31`), supporting `t0 = two_sided/alpha_test` and `t1 = render_pass` `[HYPOTHESIS]`.

## 5. Audio & Shader Inventory (`Sound/`, `BGM/`, `Shader/`) `[CONFIRMED]`

- `Sound/*.bin` (`2,325` files, `87.7 MiB`): `2,259` raw MP3 streams + `56` raw WAV (`RIFF`) files renamed to `.bin` + `10` non-audio metadata `.bin` files. `aika-convert audio` extracts/renames them without transcoding.
- `BGM/`: `51` standard `.mp3` tracks (`105.4 MiB`) + `1` `.bin`.
- `Shader/*.bin` (`65` files): compiled Direct3D 9 shader bytecode (`ps_1_1` `0xFFFF0101` / `vs_1_1` `0xFFFE0101`).
