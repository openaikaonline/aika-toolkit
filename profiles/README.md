# Client Version Profiles Schema (`profiles/*.toml`)

Use this reference when reading or adding a client profile. For the profiles currently shipped with the toolkit, see the [generated profile list](../docs/PROFILES.md).

Built-in client profiles live in this directory and are embedded into the `aika-profile` crate via `include_str!`. Library callers can load additional custom profiles from a directory with `ProfileRegistry::load_with_extra_dir`.

Profiles describe **binary format families** using descriptive `snake_case` IDs (never server or folder names). Detection works exclusively by scoring binary signatures against a client directory.

---

## Top-Level Identity Fields

| Field | Type | Required | Description |
| :--- | :--- | :---: | :--- |
| `id` | `string` | Yes | Unique `snake_case` identifier (e.g. `header12_suffix6_sl304`). |
| `display_name` | `string` | Yes | Human-readable generic family description. |
| `extends` | `string` | No | Parent profile ID (e.g. `"base"`). Tables merge recursively key by key; child keys override parent keys. |
| `abstract` | `bool` | No | Default `false`. Abstract profiles (such as `base.toml`) provide shared defaults and are skipped during auto-detection. |
| `status` | `string` | No | Confidence level: `"confirmed"`, `"hypothesis"`, or `"unknown"`; defaults to `"hypothesis"` when omitted. Only `"confirmed"` once validated against real client files / golden hashes. |
| `notes` | `string` | No | Free-form notes on observed binary characteristics. |

---

## `[detect]` — Weighted Signature Detection

| Field | Type | Description |
| :--- | :--- | :--- |
| `min_score` | `u32` | Minimum total weight required for this profile to match. Must be greater than `0` for automatic detection; an omitted or zero value never qualifies. |
| `[[detect.signature]]` | array of tables | Ordered list of binary signatures evaluated against `<client>`. |

During detection, each concrete profile's score is the sum of `weight` for every matching signature:

- The single profile with the highest score `>= min_score` wins.
- If no profile reaches `min_score`, or if two or more top profiles tie, detection returns **unknown / ambiguous** with top candidates and scores, requiring `--profile <id>`.

### Supported `kind` Values for `[[detect.signature]]`

| `kind` | Parameters | Matches When |
| :--- | :--- | :--- |
| `file_exists` | `path`, `weight` | Relative file `<client>/<path>` exists and is a regular file. |
| `dir_exists` | `path`, `weight` | Relative directory `<client>/<path>` exists and is a directory. |
| `file_size` | `path`, `equals`, `weight` | File `<client>/<path>` exists and has exact byte length `equals`. |
| `file_size_multiple_of` | `path`, `multiple`, `weight` | File `<client>/<path>` exists, is non-empty, and `size % multiple == 0`. |
| `magic_at` | `path`, `offset`, `hex`, `weight` | File `<client>/<path>` contains the exact hex bytes `hex` starting at `offset`. |
| `table_header_tag` | `glob`, `offset`, `ascii`, `weight` | Any file matching `glob` under `<client>` contains the exact ASCII bytes `ascii` at `offset`. |
| `ini_key` | `path`, `section`, `key`, `regex`, `weight` | Text/INI file `<client>/<path>` has `key` under `[section]` whose value matches `regex`. |
| `file_count` | `glob`, `min` (opt), `max` (opt), `weight` | Number of files matching `glob` under `<client>` falls within `[min, max]`. |

---

## `[table_container]`

| Field | Type | Description |
| :--- | :--- | :--- |
| `header_len` | `usize` | Leading regional header length in bytes (`12` or `0`). |
| `header_tag` | `string` | Observed ASCII prefix tag (informational, `""` if none). |
| `checksum` | `string` | Checksum algorithm identifier resolved in code (e.g. `"sum32"`). |
| `cipher` | `string` | Cipher identifier resolved in code (e.g. `"bin_key_1"`). |
| `filename_suffix` | `string` | Numeric filename suffix on localized tables (e.g. `"6"`, `"11"`, `"0"`, or `""`). |
| `string_encoding` | `string` | Primary string encoding for table/UI text (`"cp1252"`, `"cp949"`, `"shift_jis"`, `"gbk"`, `"utf-8"`). Defaults to `"cp1252"`. |
| `string_encoding_fallback` | `string` (opt) | Optional fallback encoding used when a non-ASCII string fails strict decoding under `string_encoding` (e.g. `"cp1252"` on a `"cp949"` profile). |

---

## `[tables.*]`

Each table section describes a static binary table layout and carries its own `status` (`"confirmed"` / `"hypothesis"` / `"unknown"`):

- `[tables.item_list]`: `file_glob`, `record_size`, `cipher`, `checksum`, `checksum_start_k`, `status`
- `[tables.skill_data]`: `file_glob`, `record_size`, `cipher`, `checksum`, `checksum_start_k`, `status`
- `[tables.sl]`: `file`, `record_size`, `cipher`, `checksum`, `status`
- `[tables.bone_ani_list]`: `file`, `skeleton_capacity`, `status`
- `[tables.ani_table]`: `file`, `slots`, `status`

---

## `[formats]` & `[features]`

- `[formats]`: observed format versions (`jit` magic list, `msh.version`, `ms3.magic`, `an2.versions`, `akm.zone_tag_len`).
- `[features]`: boolean capability flags consumers can rely on (`an2_scale_keys`, `tga_footerless`).
