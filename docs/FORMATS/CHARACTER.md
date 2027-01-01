# Character Assembly & Asset Linking Chain

Start here to understand how skeletons, model parts, textures, and item data come together in a character export. The linked tables describe observed relationships and remaining limits.

This document specifies how Aika Online links data tables (`BoneAniList.bin`, `ItemList*.bin`, `MeshTextureList.bin`) to skeleton (`.bon`), skinned mesh (`.msh`), and texture (`.jit`) assets.

---

## 1. Skeleton -> `.bon` -> `.msh` -> `.jit` Chain `[CONFIRMED]`

1. **`Ani/BoneAniList.bin` -> `<client>/Ani/<skeleton_name>.bon`**:
   - Active skeleton entries resolve directly to `<client>/Ani/<skeleton_name>.bon`: **`152 / 152` (`100.0%`)** in `header12_suffix6_sl304` and **`151 / 151` (`100.0%`)** in `header12_suffix11_sl72`.
   - Skeleton prefixes:
     - `CH01..CH06`: 6 playable classes (Warrior, Crusader, Sniper, Dual Gunner, Night Magician, Cleric; 6–8 equipment part slots each: `CH02` has no `06`, and `CH04` has no `05`/`06`).
     - `PR01..PR03`: Prans (fairy companions).
     - `BD01`: Mount/bird skeleton.
     - `MT01..MT*`: Monsters, bosses, and NPCs.
     - `BX*`, `DR*`, `EF*`, `FL*`, `GT*`, `TW*`, `GR*`, `PW*`, `TR*`: Interactive props, doors, effects, flags, and related scene objects.
2. **Skeleton -> `<client>/Mesh/<SKEL><PART><MODEL><LOD>.msh`**:
   - Standard 10-character naming rule:
     - `<SKEL>` (4 chars): skeleton prefix (e.g. `CH01`, `MT01`, `PR01`).
     - `<PART>` (2 digits): body/equipment part slot (`01..08` for `CH01..CH06`: `01` = Face, `02` = Hair/Head, `03` = Hair/Helm, `04` = Chest/Armor, `05`/`06` = Pants/Skirt lower-body parts, `07` = Gloves/Gauntlets, `08` = Boots).
     - `<MODEL>` (2 digits): visual model variant (`01..99`).
     - `<LOD>` (2 digits): `01` = highest detail (LOD 0), `02` = LOD 1, `03` = LOD 2.
3. **`.msh` -> `<client>/Texture/<stem>.jit`**:
   - Resolved by matching the `.msh` stem (or LOD-0 `<prefix>01` stem) via `Texture/MeshTextureList.bin` and `<client>/Texture/*.jit`.
   - Parts whose `.msh` stem does not have a matching `.jit` texture receive a flat grey `[0.5, 0.5, 0.5, 1.0]` placeholder material and are listed in CLI output.

---

## 2. Verdict on `ItemList.skin_index` Hypothesis: `[CONFIRMED]`

`ItemList.skin_index` (`offset 0x12E`) only overlaps `16 / 110` IDs in `Objects/MeshList.bin` coincidentally; it instead indexes character/equipment `<client>/Mesh/*.msh` files via `Ani/BoneAniList.bin`.

**Empirical test on `header12_suffix6_sl304` (`ItemList6.bin`, `18,921` active items)**:

- **Items with `skin_index > 0`**: `890` items total.
- **Resolution rule (`[CONFIRMED]`)**: `skin_index` is a **1-based index into `Ani/BoneAniList.bin`** (`BoneAniList[skin_index - 1].skeleton_name`), combined with `item_type` (`0` = Face -> part `01`, `1` = Hair -> part `03`/`02`, `9` = Mount, `10` = Pran, `1000+` = Mob/NPC weapon) and `mesh_id_variant` (`0x130`):
  - **Resolved to existing `<client>/Mesh/*.msh`**: **`860 / 890` (`96.6%`)**.
  - **Orphans (`30 / 890`, `3.4%`)**: `6` unused `Face10` entries (`type = 0`, variant `10`), `2` `type = 0` variant `99` props (`Flam1` and `Objeto Transparente (Porta)`), `18` hair entries (`type = 1`), and `4` unreleased mount entries (`type = 9`, `skin_index = 217`). The other `4` `type = 0` variant `10` items are NPCs (`Fazendeiro` and three name-unresolved entries) and resolve.
- **Player Armor (`item_type` `2` Helm, `3` Chest, `4` Gloves, `5` Boots)** `[CONFIRMED]`:
  - `skin_index` is `0`; instead, `class_requirement` (`0x12C`) selects the player skeleton across **all three promotion tiers** (`1..=59 -> CH{(class_requirement / 10) + 1:02}`, i.e. `1..=3 -> CH01`, `11..=13 -> CH02`, `21..=23 -> CH03`, `31..=33 -> CH04`, `41..=43 -> CH05`, `51..=53 -> CH06`; `0` = all-class).
  - `item_type` selects the part slot (`0 -> 01` Face, `1 -> 02` Hair, `2 -> 03` Helm, `3 -> 04` Armor/Chest, `4 -> 07` Gloves/Gauntlets, `5 -> 08` Boots; slots `05`/`06` are optional class-specific auxiliary parts absent on some classes such as `CH04`), `mesh_id_variant` selects `<MODEL>`, and `texture_id` (`0x138`) selects the texture variant.
  - For items with `mesh_id_variant != 0` (plus 3 `type = 2` items with `skin_index > 0`), **`3,837 / 3,957` (`96.97%`)** in `header12_suffix6_sl304` and **`3,420 / 3,585` (`95.40%`)** in `header12_suffix11_sl72` resolve directly to `<client>/Mesh/CH<cc><pp><vv>01.msh` — **`100%` of every item in that subset that ships a `.msh` file on disk**.
  - Over the full `item_type` 2..5 sets (`4,197` items in A, `3,873` in B), including `240` / `288` items with `mesh_id_variant == 0`, the resolution is **`4,017 / 4,197` (`95.71%`)** in A and **`3,636 / 3,873` (`93.88%`)** in B.
  - Complete breakdown of the `120` `mesh_id_variant != 0` subset items without a `.msh` in `header12_suffix6_sl304` (`0` exist under `02`/`03` LOD suffixes; no separate `SetItem` table exists in the client root):
    - **`6` invisible helms** (`mesh_id_variant == 99`, e.g. *Crystal Helmet*): intentionally meshless by design.
    - **`48` unshipped future sets** (`mesh_id_variant == 37` *Cyberpunk* and `38`): `.msh` armor variants stop at `36` across all classes (plus `51` on `CH01`/`CH02`).
    - **`66` numbered dev/NPC placeholders** (`mesh_id_variant ∈ {2, 15, 17, 19, 21, 22}`, e.g. `Helmet22`, `Gauntlets20`, `Boots21`): fall directly on empty numbering gaps in `<client>/Mesh/CH*.msh`.
- **Static Weapons & Shields (`item_type = 7`, etc.)**:
  - Carry static `.MS3` prop references in `mesh_variants_extra[2]` (offset `0x136`, e.g. `Escudo24`, value `5601`) rather than skinned `.msh` files `[CONFIRMED]`.
