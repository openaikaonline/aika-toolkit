# Character Assembly & Asset Linking Chain

This document specifies how Aika Online links data tables (`BoneAniList.bin`, `ItemList*.bin`, `MeshTextureList.bin`) to skeleton (`.bon`), skinned mesh (`.msh`), and texture (`.jit`) assets.

---

## 1. Skeleton -> `.bon` -> `.msh` -> `.jit` Chain `[CONFIRMED]`

1. **`Ani/BoneAniList.bin` -> `<client>/Ani/<skeleton_name>.bon`**:
   - Active skeleton entries (`152` in `header12_suffix6_sl304`, `151` in `header12_suffix11_sl72`) resolve **`152 / 152` (`100.0%`)** directly to `<client>/Ani/<skeleton_name>.bon`.
   - Skeleton prefixes:
     - `CH01..CH06`: 6 playable classes (Warrior, Crusader, Sniper, Dual Gunner, Night Magician, Cleric; `8` equipment part slots each).
     - `PR01..PR03`: Prans (fairy companions).
     - `BD01`: Mount/bird skeleton.
     - `MT01..MT*`: Monsters, bosses, and NPCs.
     - `BX*`, `DR*`, `EF*`, `FL*`, `PW*`, `TR*`: Interactive props, doors, effects, flags.
2. **Skeleton -> `<client>/Mesh/<SKEL><PART><MODEL><LOD>.msh`**:
   - Standard 10-character naming rule:
     - `<SKEL>` (4 chars): skeleton prefix (e.g. `CH01`, `MT01`, `PR01`).
     - `<PART>` (2 digits): body/equipment part slot (`01..08` for `CH01..CH06`: `01` = Face, `02` = Hair/Head, `03` = Hair/Helm, `04` = Chest/Armor, `05` = Gloves, `06` = Pants/Boots, `07` = Boots/Lower, `08` = Cape/Extra).
     - `<MODEL>` (2 digits): visual model variant (`01..99`).
     - `<LOD>` (2 digits): `01` = highest detail (LOD 0), `02` = LOD 1, `03` = LOD 2.
3. **`.msh` -> `<client>/Texture/<stem>.jit`**:
   - Resolved by matching the `.msh` stem (or LOD-0 `<prefix>01` stem) via `Texture/MeshTextureList.bin` and `<client>/Texture/*.jit`.
   - Parts whose `.msh` stem does not have a matching `.jit` texture receive a flat grey `[0.5, 0.5, 0.5, 1.0]` placeholder material and are listed in CLI output.

---

## 2. Verdict on `ItemList.mesh_id_equip` Hypothesis: `[CONFIRMED]`

In MT, we observed that `ItemList.mesh_id_equip` (`offset 0x12E`) only matched `16 / 110` IDs in `Objects/MeshList.bin` and hypothesized that it instead indexes character/equipment `<client>/Mesh/*.msh` files.

**Empirical test on `header12_suffix6_sl304` (`ItemList6.bin`, `18,921` active items)**:
- **Items with `mesh_id_equip > 0`**: `890` items total.
- **Resolution rule (`[CONFIRMED]`)**: `mesh_id_equip` is a **1-based index into `Ani/BoneAniList.bin`** (`BoneAniList[mesh_id_equip - 1].skeleton_name`), combined with `item_type` (`0` = Face -> part `01`, `1` = Hair -> part `03`/`02`, `9` = Mount, `10` = Pran, `1000+` = Mob/NPC weapon) and `mesh_id_variant` (`0x130`):
  - **Resolved to existing `<client>/Mesh/*.msh`**: **`858 / 890` (`96.4%`)**!
  - **Orphans (`32 / 890`, `3.6%`)**: `10` unused `Face10` entries (`type = 0`), `18` hair entries (`type = 1`), and `4` unreleased mount entries (`type = 9`, `mesh_id_equip = 217`).
- **Player Armor (`item_type` `2` Helm, `3` Chest, `4` Gloves, `5` Boots)**:
  - `mesh_id_equip` is `0`; instead, `class_mask` (`0x12C`) selects the player skeleton (`1/2 -> CH01`, `11/12 -> CH02`, `21/22 -> CH03`, `31/32 -> CH04`, `41/42 -> CH05`, `51/52 -> CH06`), `item_type` selects the part slot (`2 -> 02`, `3 -> 04`, `4 -> 05`, `5 -> 06`), `mesh_id_variant` selects `<MODEL>`, and `texture_id` (`0x138`) selects the texture variant.
  - Under this rule, `1,014 / 1,859` (`54.5%`) of base-class armor entries resolve directly to `<client>/Mesh/CH<cc><pp><vv>01.msh` (remaining entries use costume/set-item override tables in `UI/SetItem*.bin` or promoted-class mappings `[HYPOTHESIS]`).
- **Static Weapons & Shields (`item_type = 7`, etc.)**:
  - Carry static `.MS3` prop references in `unk_0x136` (e.g. `Escudo24`, `unk_0x136 = 5601`) rather than skinned `.msh` files `[HYPOTHESIS]`.
