# Extraction coverage audit

This document distinguishes file inventory, parsing and output. It describes
the current implementation, not a guarantee that every asset from every client
version has been decoded. The legacy `FIELD-AUDIT.md` is a dated field-level
snapshot; its historical struct and verdict counts do not include every later
type or field.

## Inventory is not extraction

`aika-convert assets` traverses the resolved root, hashes each file and assigns
an action by folder, extension and filename. `unclassified = 0` means the
classifier has a fallback; it does not mean every file has a decoder or that a
command produced output. `--copy-raw` copies only entries classified `copy`;
it does not copy entries classified `convert` or `inventory` as a fallback
when conversion is incomplete or fails.

Use `assets --copy-all` with a disjoint output directory to preserve every
traversed regular file, including metadata and `convert` or `inventory` entries.
Symbolic links are not traversed. The resulting raw copies preserve bytes but
do not establish structured decoding or field semantics.

This distinction was reproduced with three synthetic four-byte files:

| Input | Inventory action and command | Observed result |
|---|---|---|
| `Sound/example.bin` with an unrecognized signature | `convert / audio` | `audio` increments `sound_other_skipped`; `--copy-raw` does not preserve it. |
| `Effect/EffectEdge.bin` | `convert / effects` | `effects --limit 0` writes no output for this file; `--copy-raw` does not preserve it. |
| `UI/SomeScene.bin` | `convert / ui` | The classifier matches `scene` anywhere in the name; the scene exporter only considers filenames beginning with `LoginScene`, `SelCharScene`, or `FieldScene`. `--copy-raw` does not preserve it. |

The examples test routing and preservation, not whether their synthetic bytes
are valid game records. Conversely, a file classified `copy` is preserved as
raw bytes when `--copy-raw` succeeds, but is not thereby decoded.

## Effects and tables

`effects` exports a bounded number of resolved mesh/billboard samples and
full-table JSON for Mesh, Bill, Decal, Tail, Part, Skill, Contain and Mob.
These table outputs are registered and propagate failures. The decoded fields
do not represent every source byte, and other inputs classified `effect` do not
necessarily have an independent export. See [EFFECTS.md](FORMATS/EFFECTS.md).

The `aika-formats` library contains parsers such as `parse_set_item_records`,
`parse_pack_item_records`, `parse_rand_item_records`, `parse_map_att`,
`parse_zone_connect` and `parse_setitem_effect_records`. Their existence does
not imply that `aika-convert table all` exports them: that command iterates the
12 `TableKind::ALL` entries. Some data are used by other commands; check the
actual command and output path before relying on a particular export.

## Known field and scene limits

- `ItemRecord.class_requirement` is the class/rank composite formerly named
  `class_mask`; the distinct client bitmask at `0x14C` is `class_bitmask`.
  The table CLI retains the old JSON names `class_mask`, `mesh_id_equip`, and
  `set_id` as compatibility aliases for `class_requirement`, `skin_index`,
  and `tint_id` respectively.
- Several set-item and mesh-effect fields have historical names that do not
  match their documented source meaning. Their names remain part of the JSON
  interface; consult [FIELD-AUDIT.md](FORMATS/FIELD-AUDIT.md) before interpreting
  them, and retain unproven fields as raw values.
- Scene widget scanning is not a complete decoder: exact record sizes are
  established for types 1, 4 and 15, while streams containing other types can
  fall back to a four-byte scan. Extracted candidates are not proof of complete
  or correctly reconstructed UI layouts.
- Export coverage depends on client files, profile and command options. For
  example, `effects --limit` bounds sample output and `ui --max-icons` bounds
  individual icon crops. An audit of one set of clients does not establish
  completeness for another.

For known rendering approximations, data gaps and unverified semantics, also see
[LIMITATIONS.md](LIMITATIONS.md), [STATUS.md](STATUS.md), and the relevant
format specification. No source game assets are included in this repository.
