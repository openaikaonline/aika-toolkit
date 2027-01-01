# Runtime Asset Pack (`aika-pack.json`) - our format

Use this page when producing or consuming a toolkit runtime pack. For a recorded example run and its failures, see the [pack report](../PACK_REPORT.md).

This is **not** an original Aika format. It is the interchange format between
`aika-convert` and the `aika-online` client (`aika-asset-pack`). The client
never reads original game files.

## Command

```bash
aika-convert --client-dir <CLIENT> convert --out out/pack --content-version 2026.12.15
```

`convert` runs every supported batch converter (textures, tables, meshes,
characters, animations, maps, effects, UI) and writes:

- `aika-pack.json` - the manifest below.
- `failures.json` - one entry per file/item that failed, with the error text.
- the converted files themselves under `out/pack/<kind>/...`.

Use `--resume` to keep existing non-empty outputs, `--jobs N` to choose worker
threads.

## Manifest

```json
{
  "format_version": 1,
  "content_version": "2026.12.15",
  "generator": "aika-convert",
  "source_profile": "header12_suffix11_sl72",
  "content_hash": "<sha256 of sorted path\\0sha256 lines>",
  "assets": [
    {
      "id": "model.characters.ch01",
      "kind": "model",
      "path": "characters/ch01.glb",
      "sha256": "<64 hex>",
      "size": 123456
    }
  ],
  "failures": [
    { "item": "CH99.bon", "error": "missing mesh part" }
  ]
}
```

- `format_version` is bumped on incompatible changes.
- `content_hash` is the sha256 of the sorted `path\0sha256\n` lines, so two
  packs with the same files in a different order hash identically.
- `kind` is one of `model`, `texture`, `ui_atlas`, `ui_layout`, `table`, or
  `effect`. `pack.rs` currently classifies other files as `table` (fallback);
  `audio` and `font` are not emitted by the pack converter.
- `id` is namespaced by kind and derived from the relative path without its
  extension (`model.characters.ch01`). Collisions get a numeric suffix.
- `path` is always relative to the pack root and must not contain `..`.

## Client verification

`aika-asset-pack` parses this manifest, rejects unsafe paths and malformed
hashes, verifies each file's size and sha256 before use, caches decoded bytes
with an LRU, watches files for hot reload in development, and shows a visible
placeholder instead of panicking when an asset is missing.

## Tests

`crates/aika-convert/src/pack.rs` covers hashing, classification, unique ids,
failure aggregation and order-independent content hashes with synthetic files.
