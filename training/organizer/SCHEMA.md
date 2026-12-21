# Organizer dataset schema (v1)

One JSON object per line (`.jsonl`, UTF-8). Every row describes one desktop item
as FOMD's Rust scanner would see it, plus the label a careful human would give it.

| field            | type                          | required | notes |
|------------------|-------------------------------|----------|-------|
| `id`             | string                        | yes      | unique within the file |
| `kind`           | enum `shortcut` `executable` `file` `folder` `url` `virtual` | yes | `virtual` = shell item with no filesystem path (Recycle Bin, This PC) |
| `name`           | string                        | yes      | display name *with* extension for files, without `.lnk` for shortcuts |
| `target`         | string \| null                | no       | shortcut destination path or URL (`url` kind) |
| `exe`            | string \| null                | no       | executable file name, e.g. `Code.exe` |
| `extension`      | string \| null                | no       | lowercase, no dot, e.g. `pdf`; null for folders/shortcuts |
| `publisher`      | string \| null                | no       | `CompanyName` from version resources |
| `description`    | string \| null                | no       | `FileDescription` from version resources |
| `folder_context` | array of string               | yes      | names of entries *inside* a folder (max 12) or names of sibling desktop folders; `[]` if none |
| `usage`          | object \| null                | no       | `{"run_count": int\|null, "last_used_days": int\|null}`; null = unknown |
| `icon_colors`    | array of 9 floats \| null     | no       | normalized histogram: 8 hue bins (0°,45°,…,315°) + 1 gray/unsaturated bin, sums to 1 |
| `size_bytes`     | int \| null                   | no       | file size; null for shortcuts/folders/virtual |
| `label`          | category (below)              | yes      | primary category |
| `secondary`      | array of category             | yes      | 0–2 plausible alternative categories, never containing `label` |
| `placement`      | enum `pin` `group` `file_away`| yes      | `pin`: keep prominent on desktop (Recycle Bin, very frequently used); `group`: keep on desktop in a category group (most shortcuts); `file_away`: move into a folder (loose files) |
| `source`         | string                        | no       | free-form provenance, e.g. `codex-handwritten`, `codex-generator` |

## Categories

Application categories (valid for `shortcut`, `executable`, `url`, `virtual`):
`games` `development` `creative` `productivity` `communication` `browsers`
`media` `utilities` `system` `misc_app`

File categories (valid for `file`, `folder`):
`documents` `images` `videos` `audio` `archives` `installers` `school`
`code_project` `misc_file`

Rules the validator enforces:

* app kinds must use app categories, file kinds must use file categories
  (an installer `.exe`/`.msi` sitting loose on the desktop is `kind: file`, `label: installers`);
* `secondary` uses the same family as `label` and does not contain it;
* `icon_colors` has exactly 9 non-negative values summing to 1 ± 0.02;
* `folder` rows have `extension: null`;
* `virtual` rows have `placement: pin` or `group`, never `file_away`;
* `file`/`folder` rows labelled anything other than `code_project` may not be `pin`.

Train/eval split is **not** stored in the data. `validate.py` assigns it
deterministically by hashing the normalized application/file stem, so every
variant of the same app (e.g. `Steam`, `Steam (2)`) lands in the same split.
