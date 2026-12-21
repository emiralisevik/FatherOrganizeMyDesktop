# Inspector dataset schema (v1)

`generator.py` writes one compressed NumPy archive per split:
`data/train.npz` and `data/eval.npz`.

| array   | dtype   | shape              | meaning |
|---------|---------|--------------------|---------|
| `X`     | uint8   | `[N, 100, 160, 3]` | rendered preview canvas (RGB, row-major), exactly what `src/preview.rs` produces |
| `Y`     | float32 | `[N, 10]`          | criterion scores in `[0, 1]`, order below |
| `style` | int8    | `[N]`              | index into `STYLES` (how the arrangement was generated) |
| `pairs` | int32   | `[P, 2]`           | `(better, worse)` sample indices from the same desktop context whose overall scores differ by more than 0.08 |

Criterion order (`Y[:, k]`), same as `src/inspector/analytic.rs::CRITERIA`:

0 `alignment`, 1 `spacing`, 2 `balance`, 3 `group_separation`, 4 `clutter_density`,
5 `color_consistency`, 6 `empty_space`, 7 `label_readability`,
8 `wallpaper_obstruction`, 9 `overall`.

## How samples are made

Each **context** fixes a display (resolution, DPI scale, icon size, grid
spacing, taskbar edge), a procedural wallpaper, a procedural icon set, item
groups and label lengths. Each context produces two arrangements, sample `2i`
(a tidy column/row layout) and sample `2i+1` (a random style that may be good,
mediocre or deliberately defective), so `pairs` contains genuine "same
desktop, A is clearly better than B" comparisons.

Arrangement styles: `tidy_columns`, `tidy_rows`, `packed` (no group gaps),
`scatter`, `jitter` (off-grid), `overlap` (stacked icons), `clump` (block in
the middle), `edges` (icons strewn around the border), `mixed` (groups
shuffled), `spread` (groups dropped at random spots).

Varied per context: resolution (12 kinds, 1280×800 to 3840×2160 and
ultrawide), DPI scale 100–200%, icon size small/medium/large, grid spacing
jitter, taskbar edge, 3–200 icons, 1–8 groups, colour-coherent or random
groups, label length 3–30 characters, bright or dark wallpapers, optional
high-contrast wallpaper subject.

## Held-out generalization

| split | wallpaper families | icon shapes |
|-------|--------------------|-------------|
| train | solid, linear, blobs, waves, landscape, noise | square, circle, rounded, glyph |
| eval  | radial, geometric, bokeh, split               | diamond, triangle, ring, split |

No photographs, screenshots, real icons, copyrighted wallpapers, characters
or audio are used anywhere. Everything is drawn procedurally.

## Labels

`Y` comes from `training/common/fomd_criteria.py`, an analytic scorer that
sees the exact geometry, groups and wallpaper. The CNN is trained to recover
those judgements from pixels alone. The Rust twin of the scorer
(`src/inspector/analytic.rs`) is the labelled fallback when no trained
Inspector is embedded.
