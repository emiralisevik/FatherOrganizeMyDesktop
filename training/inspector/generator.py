"""Procedural desktop generator for training the Inspector.

Every sample is a synthetic desktop: a procedural wallpaper, procedural icons,
labels, a taskbar, and an arrangement ranging from immaculate to deranged. It is
rendered with the exact renderer the app uses (fomd_render) and labelled with
the analytic criteria (fomd_criteria). No screenshots, photos, copyrighted
wallpapers or icons are used.

Train and eval use DIFFERENT wallpaper families and DIFFERENT icon sets.
Each "context" (same display/wallpaper/icons) yields two arrangements, giving
pairwise comparisons where one is clearly preferable.

usage: python generator.py --contexts-train 8000 --contexts-eval 1500 --out data
"""
from __future__ import annotations

import argparse
import math
import os
import sys
import time
from multiprocessing import Pool

import numpy as np

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "common"))
from fomd_criteria import score  # noqa: E402
from fomd_render import canvas_map, render  # noqa: E402

RESOLUTIONS = [(1920, 1080), (1366, 768), (2560, 1440), (1440, 900), (1600, 900), (3840, 2160),
               (1280, 1024), (3440, 1440), (1280, 800), (1680, 1050), (1920, 1200), (2560, 1080)]
TRAIN_WALLPAPERS = ["solid", "linear", "blobs", "waves", "landscape", "noise"]
EVAL_WALLPAPERS = ["radial", "geometric", "bokeh", "split"]
TRAIN_ICONS = ["square", "circle", "rounded", "glyph"]
EVAL_ICONS = ["diamond", "triangle", "ring", "split"]
STYLES = ["tidy_columns", "tidy_rows", "packed", "scatter", "jitter", "overlap", "clump", "edges", "mixed", "spread", "blocks", "sprawl"]


# ----------------------------------------------------------------- colour

def hsv(h, s, v):
    h = (h % 360) / 60.0
    c = v * s
    x = c * (1 - abs(h % 2 - 1))
    r, g, b = [(c, x, 0), (x, c, 0), (0, c, x), (0, x, c), (x, 0, c), (c, 0, x)][int(h) % 6]
    m = v - c
    return np.array([(r + m) * 255, (g + m) * 255, (b + m) * 255], np.float32)


def hue_bin(mini: np.ndarray) -> int:
    """Dominant bin of the same 9-bin histogram as util::hue_histogram."""
    px = mini.reshape(-1, 4).astype(np.float32)
    a = px[:, 3] / 255
    rgb = px[:, :3] / 255
    mx, mn = rgb.max(1), rgb.min(1)
    d = mx - mn
    s = np.where(mx > 1e-6, d / np.maximum(mx, 1e-6), 0)
    r, g, b = rgb[:, 0], rgb[:, 1], rgb[:, 2]
    dd = np.maximum(d, 1e-6)
    h = np.where(mx == r, 60 * (((g - b) / dd) % 6), np.where(mx == g, 60 * ((b - r) / dd + 2), 60 * ((r - g) / dd + 4)))
    h = np.where(d <= 1e-6, 0, h)
    bins = np.where((s < 0.22) | (mx < 0.15), 8, ((h + 22.5) / 45).astype(int) % 8)
    hist = np.zeros(9)
    np.add.at(hist, bins[a >= 0.25], a[a >= 0.25])
    return int(hist.argmax()) if hist.sum() > 0 else 8


# ----------------------------------------------------------------- wallpapers

def wallpaper(kind: str, w: int, h: int, rng: np.random.Generator):
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    u, v = xx / max(w - 1, 1), yy / max(h - 1, 1)
    base_h = rng.uniform(0, 360)
    light = rng.random() < 0.2  # bright wallpapers make white labels hard to read
    val = rng.uniform(0.75, 1.0) if light else rng.uniform(0.15, 0.7)
    sat = rng.uniform(0.0, 0.3) if light else rng.uniform(0.2, 0.9)
    c1 = hsv(base_h, sat, val)
    c2 = hsv(base_h + rng.uniform(30, 180), sat, np.clip(val + rng.uniform(-0.3, 0.3), 0.05, 1))
    img = np.zeros((h, w, 3), np.float32)
    if kind == "solid":
        img[:] = c1
    elif kind == "linear":
        ang = rng.uniform(0, math.pi)
        t = np.clip(u * math.cos(ang) + v * math.sin(ang), 0, 1)[..., None]
        img = c1 * (1 - t) + c2 * t
    elif kind == "blobs":
        img[:] = c1
        for _ in range(rng.integers(2, 6)):
            cx, cy, r = rng.uniform(0, 1), rng.uniform(0, 1), rng.uniform(0.1, 0.4)
            m = np.exp(-(((u - cx) ** 2 + (v - cy) ** 2) / (2 * r * r)))[..., None]
            img = img * (1 - m) + hsv(rng.uniform(0, 360), sat, val) * m
    elif kind == "waves":
        f = rng.uniform(2, 8)
        t = (0.5 + 0.5 * np.sin(2 * math.pi * f * (u + 0.3 * np.sin(2 * math.pi * v))))[..., None]
        img = c1 * (1 - t) + c2 * t
    elif kind == "landscape":
        t = v[..., None]
        img = hsv(rng.uniform(180, 240), 0.5, 0.9) * (1 - t) + hsv(rng.uniform(20, 60), 0.4, 0.8) * t
        horizon = 0.55 + 0.1 * np.sin(2 * math.pi * (u * rng.uniform(1, 3) + rng.uniform(0, 1))) * rng.uniform(0.3, 1)
        img = np.where((v > horizon)[..., None], hsv(rng.uniform(80, 150), 0.6, rng.uniform(0.2, 0.5)), img)
    elif kind == "noise":
        n = rng.random((max(-(-h // 6), 2), max(-(-w // 6), 2))).astype(np.float32)
        n = np.kron(n, np.ones((6, 6), np.float32))[:h, :w]
        n = (n + np.roll(n, 3, 0) + np.roll(n, 3, 1)) / 3
        img = c1 * (1 - n[..., None]) + c2 * n[..., None]
    elif kind == "radial":
        cx, cy = rng.uniform(0.2, 0.8), rng.uniform(0.2, 0.8)
        t = np.clip(np.sqrt((u - cx) ** 2 + (v - cy) ** 2) * 1.6, 0, 1)[..., None]
        img = c1 * (1 - t) + c2 * t
    elif kind == "geometric":
        img[:] = c1
        for _ in range(rng.integers(4, 12)):
            x0, y0 = rng.integers(0, w), rng.integers(0, h)
            x1, y1 = x0 + rng.integers(4, w // 2 + 5), y0 + rng.integers(4, h // 2 + 5)
            img[y0:y1, x0:x1] = hsv(rng.uniform(0, 360), sat, rng.uniform(0.2, 0.95))
    elif kind == "bokeh":
        img[:] = c1 * 0.6
        for _ in range(rng.integers(6, 20)):
            cx, cy, r = rng.uniform(0, 1), rng.uniform(0, 1), rng.uniform(0.02, 0.12)
            m = (((u - cx) ** 2 + ((v - cy) * h / w) ** 2) < r * r)[..., None] * 0.5
            img = img * (1 - m) + hsv(rng.uniform(0, 360), 0.5, 1.0) * m
    elif kind == "split":
        t = (u * rng.uniform(0.5, 1.5) + v > 1.0)[..., None]
        img = np.where(t, c2, c1)
    # optional high-contrast subject (sun, logo, person-shaped blob) that icons should not cover
    if rng.random() < 0.55:
        cx = rng.choice([rng.uniform(0.15, 0.35), rng.uniform(0.4, 0.6), rng.uniform(0.65, 0.85)])
        cy, r = rng.uniform(0.25, 0.7), rng.uniform(0.06, 0.18)
        col = hsv(rng.uniform(0, 360), rng.uniform(0.5, 1), 1.0 if rng.random() < 0.5 else 0.1)
        m = ((((u - cx) * w / h) ** 2 + (v - cy) ** 2) < r * r)[..., None]
        img = np.where(m, col, img)
        if rng.random() < 0.5:  # inner detail = extra saliency
            m2 = ((((u - cx) * w / h) ** 2 + (v - cy) ** 2) < (r * 0.5) ** 2)[..., None]
            img = np.where(m2, 255 - col, img)
    return np.clip(img, 0, 255).astype(np.uint8)


# ----------------------------------------------------------------- icons

def icon(kind: str, rng: np.random.Generator, hue: float):
    m = np.zeros((8, 8, 4), np.uint8)
    yy, xx = np.mgrid[0:8, 0:8]
    cx = cy = 3.5
    if kind == "square":
        mask = (xx >= 1) & (xx <= 6) & (yy >= 1) & (yy <= 6)
    elif kind == "circle":
        mask = (xx - cx) ** 2 + (yy - cy) ** 2 <= 12.5
    elif kind == "rounded":
        mask = ((xx >= 0) & (xx <= 7) & (yy >= 1) & (yy <= 6)) & ~(((xx == 0) | (xx == 7)) & ((yy == 1) | (yy == 6)))
    elif kind == "glyph":
        mask = (xx >= 1) & (xx <= 6) & (yy >= 0) & (yy <= 7)
    elif kind == "diamond":
        mask = np.abs(xx - cx) + np.abs(yy - cy) <= 4
    elif kind == "triangle":
        mask = (yy >= 1) & (np.abs(xx - cx) <= (yy - 0.5) * 0.6)
    elif kind == "ring":
        d = (xx - cx) ** 2 + (yy - cy) ** 2
        mask = (d <= 14) & (d >= 3)
    else:  # split
        mask = (xx >= 0) & (yy >= 1) & (yy <= 6)
    sat = rng.uniform(0.15, 1.0) if rng.random() > 0.12 else 0.05
    val = rng.uniform(0.45, 1.0)
    c1 = hsv(hue, sat, val)
    c2 = hsv(hue + rng.uniform(-25, 25), sat * 0.8, min(val * 1.2, 1))
    col = np.where(((xx + yy) % 4 < 2)[..., None], c1, c2)
    if kind == "glyph":
        col[2:6, 3:5] = 255 - c1
    if kind == "split":
        col[:, 4:] = hsv(hue + 180, sat, val)
    m[..., :3] = col.astype(np.uint8)
    m[..., 3] = np.where(mask, 255, 0)
    return m


# ----------------------------------------------------------------- displays & arrangements

def display(rng):
    W, H = RESOLUTIONS[rng.integers(len(RESOLUTIONS))]
    scale = rng.choice([1.5, 2.0]) if W >= 3840 else rng.choice([1.0, 1.25, 1.5]) if W >= 2560 else rng.choice([1.0, 1.0, 1.25])
    base = rng.choice([32, 48, 48, 48, 96])
    cw, ch = {32: (65, 75), 48: (75, 100), 96: (130, 150)}[int(base)]
    cell_w = int(cw * scale + rng.integers(-3, 4))
    cell_h = int(ch * scale + rng.integers(-3, 4))
    icon_px = int(base * scale)
    tb = int(rng.choice([40, 48]) * scale)
    side = rng.choice(["bottom"] * 17 + ["top", "left", "right"])
    work = {"bottom": (0, 0, W, H - tb), "top": (0, tb, W, H), "left": (int(62 * scale), 0, W, H), "right": (0, 0, W - int(62 * scale), H)}[side]
    mon = {"full": (0, 0, W, H), "work": work, "dpi": int(round(96 * scale))}
    origin = (work[0] + int(rng.integers(0, 9)), work[1] + int(rng.integers(2, 11)))
    return mon, origin, cell_w, cell_h, icon_px


def grid_dims(mon, origin, cw, ch):
    return max((mon["work"][2] - origin[0]) // cw, 1), max((mon["work"][3] - origin[1]) // ch, 1)


def tidy(n_per_group, cols, rows, rng, flow, anchor_end, gap, max_run, start=0):
    """Returns list of (col,row) per item in group order, or None if it does not fit."""
    nmaj, nmin = (cols, rows) if flow == "columns" else (rows, cols)
    run = min(max_run, nmin) if max_run else nmin
    cells, major = [], start
    for gsize in n_per_group:
        minor = 0
        placed = 0
        while placed < gsize:
            if minor >= run:
                major += 1
                minor = 0
            if major >= nmaj:
                return None
            maj = nmaj - 1 - major if anchor_end else major
            cells.append((maj, minor) if flow == "columns" else (minor, maj))
            minor += 1
            placed += 1
        major += 1 + gap
    return cells


def blocks(sizes, cols, rows, gap, max_h, anchor_end):
    """Fences-style: each group a near-square block, stacked down bands from the edge."""
    cells, band_x, band_w, row = [], 0, 0, 0
    for n in sizes:
        mh = max(1, min(max_h, rows))
        w0 = -(-n // mh)
        h = -(-n // w0)
        w = -(-n // h)
        while True:
            if band_x + w > cols:
                return None
            if row + h > rows:
                band_x += max(band_w, 1) + (gap if band_w else 0)
                band_w, row = 0, 0
                continue
            break
        for i in range(n):
            c = band_x + i // h
            cells.append((cols - 1 - c if anchor_end else c, row + i % h))
        band_w = max(band_w, w)
        row += h + gap
    return cells


def arrange(style, sizes, mon, origin, cw, ch, rng):
    cols, rows = grid_dims(mon, origin, cw, ch)
    n = sum(sizes)
    pos = None
    wl, wt, wr, wb = mon["work"]

    def to_xy(cells, jitter=0.0):
        return [(origin[0] + c * cw + int(rng.normal(0, jitter)), origin[1] + r * ch + int(rng.normal(0, jitter))) for c, r in cells]

    if style in ("tidy_columns", "tidy_rows", "jitter", "overlap", "mixed"):
        flow = "rows" if style == "tidy_rows" else "columns"
        for gap in ([int(rng.integers(1, 3)), 1, 0] if style != "mixed" else [0]):
            cells = tidy(sizes, cols, rows, rng, flow, rng.random() < 0.25, gap, int(rng.choice([0, 0, 6, 8])) if flow == "columns" else 0)
            if cells:
                break
        if cells is None:
            style = "scatter"
        else:
            jit = rng.uniform(4, 0.35 * cw) if style == "jitter" else 0.0
            pos = to_xy(cells, jit)
            if style == "overlap":
                k = max(1, int(n * rng.uniform(0.05, 0.4)))
                for i in rng.choice(n, size=min(k, n), replace=False):
                    j = int(rng.integers(n))
                    pos[i] = (pos[j][0] + int(rng.integers(-cw // 4, cw // 4 + 1)), pos[j][1] + int(rng.integers(-ch // 4, ch // 4 + 1)))
    if style == "blocks":
        cells = blocks(sizes, cols, rows, 1, int(rng.choice([3, 4, 4, 5])), rng.random() < 0.2)
        pos = to_xy(cells) if cells else None
        if pos is None:
            style = "tidy_columns"
            cells = tidy(sizes, cols, rows, rng, "columns", False, 1, 0) or tidy(sizes, cols, rows, rng, "columns", False, 0, 0)
            pos = to_xy(cells) if cells else None
    if style == "sprawl":
        # each group in its own columns, spread evenly over the whole width (the "spreadsheet" look)
        k = len(sizes)
        run = max(1, min(rows, int(rng.integers(2, rows + 1))))
        need = sum(-(-g // run) for g in sizes)
        gap = max(1, (cols - need) // max(k, 1))
        cells = tidy(sizes, cols, rows, rng, "columns", False, gap, run) or tidy(sizes, cols, rows, rng, "columns", False, 1, run)
        pos = to_xy(cells) if cells else None
    if style == "packed":
        cells = tidy([n], cols, rows, rng, "columns", False, 0, 0)
        pos = to_xy(cells) if cells else None
        if pos is None:
            style = "scatter"
    if style == "clump":
        side = int(math.ceil(math.sqrt(n)))
        hi = max(cols - side, 0)
        c0 = int(rng.integers(min(cols // 4, hi), hi + 1))
        r0 = int(rng.integers(0, max(rows - side, 0) + 1))
        cells = [(c0 + i % side, r0 + i // side) for i in range(n)]
        pos = to_xy(cells)
    if style == "edges":
        ring = [(c, 0) for c in range(cols)] + [(cols - 1, r) for r in range(1, rows)] + [(c, rows - 1) for c in range(cols - 2, -1, -1)] + [(0, r) for r in range(rows - 2, 0, -1)]
        rng.shuffle(ring)
        cells = ring[:n] if n <= len(ring) else ring + [(int(rng.integers(cols)), int(rng.integers(rows))) for _ in range(n - len(ring))]
        pos = to_xy(cells)
    if style == "spread":
        pos = []
        for g in sizes:
            c0, r0 = int(rng.integers(0, cols)), int(rng.integers(0, rows))
            w = max(1, int(math.ceil(g / max(rows // 3, 1))))
            for i in range(g):
                pos.append((origin[0] + min(c0 + i // max(rows // 3, 1), cols - 1) * cw, origin[1] + min(r0 + i % max(rows // 3, 1), rows - 1) * ch))
            _ = w
    if style == "scatter" or pos is None:
        pos = [(int(rng.integers(wl, max(wr - cw, wl + 1))), int(rng.integers(wt, max(wb - ch, wt + 1)))) for _ in range(n)]
    return pos


def make_context(seed: int, split: str):
    rng = np.random.default_rng(seed)
    mon, origin, cw, ch, icon_px = display(rng)
    m = canvas_map(mon["full"][2], mon["full"][3])
    dw, dh = max(m[3], 1), max(m[4], 1)
    wp_kinds = TRAIN_WALLPAPERS if split == "train" else EVAL_WALLPAPERS
    ic_kinds = TRAIN_ICONS if split == "train" else EVAL_ICONS
    wp = wallpaper(wp_kinds[rng.integers(len(wp_kinds))], dw, dh, rng)
    cols, rows = grid_dims(mon, origin, cw, ch)
    cap = max(int(cols * rows * 0.85), 3)
    r = rng.random()
    n = int(rng.integers(3, 16) if r < 0.4 else rng.integers(16, 51) if r < 0.82 else rng.integers(51, 201))
    n = min(n, cap)
    k = int(min(rng.integers(1, 9), n))
    cuts = np.sort(rng.choice(np.arange(1, n), size=k - 1, replace=False)) if k > 1 else np.array([], int)
    sizes = np.diff(np.concatenate([[0], cuts, [n]])).astype(int).tolist()
    coherent = rng.random() < 0.5
    group_hue = [rng.uniform(0, 360) for _ in sizes]
    shape = ic_kinds[rng.integers(len(ic_kinds))]
    minis, groups, hues, labels = [], [], [], []
    for gi, gs in enumerate(sizes):
        for _ in range(gs):
            hue = group_hue[gi] + rng.normal(0, 15) if coherent else rng.uniform(0, 360)
            mi = icon(shape if rng.random() < 0.7 else ic_kinds[rng.integers(len(ic_kinds))], rng, hue)
            minis.append(mi)
            groups.append(gi)
            hues.append(hue_bin(mi))
            labels.append(int(rng.integers(3, 31)))
    return rng, mon, origin, cw, ch, icon_px, wp, sizes, minis, groups, hues, labels


def sample(mon, origin, cw, ch, icon_px, wp, pos, minis, groups, hues, labels, shuffle_groups, rng):
    g = list(groups)
    if shuffle_groups:
        perm = rng.permutation(len(g))
        minis = [minis[i] for i in perm]
        hues = [hues[i] for i in perm]
        labels = [labels[i] for i in perm]
        g = [g[i] for i in perm]
    icons = [(x, y, labels[i], minis[i]) for i, (x, y) in enumerate(pos)]
    img = render(mon, cw, ch, icon_px, wp, icons)
    items = [(x, y, g[i], hues[i], labels[i]) for i, (x, y) in enumerate(pos)]
    y = score(mon, origin, cw, ch, icon_px, wp, items)
    return img, y


def build(args):
    seed, split = args
    rng, mon, origin, cw, ch, icon_px, wp, sizes, minis, groups, hues, labels = make_context(seed, split)
    good_style = rng.choice(["blocks", "blocks", "tidy_columns", "tidy_rows"])
    other = STYLES[rng.integers(len(STYLES))]
    out = []
    for style in (good_style, other):
        pos = arrange(style, sizes, mon, origin, cw, ch, rng)
        img, y = sample(mon, origin, cw, ch, icon_px, wp, pos, minis, groups, hues, labels, style == "mixed", rng)
        out.append((img, y, STYLES.index(style)))
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--contexts-train", type=int, default=8000)
    ap.add_argument("--contexts-eval", type=int, default=1500)
    ap.add_argument("--out", default=os.path.join(os.path.dirname(os.path.abspath(__file__)), "data"))
    ap.add_argument("--workers", type=int, default=max(os.cpu_count() - 1, 1))
    ap.add_argument("--previews", type=int, default=24, help="also save this many PNG examples")
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    for split, count, base in (("train", a.contexts_train, 1_000_000), ("eval", a.contexts_eval, 9_000_000)):
        t0 = time.time()
        with Pool(a.workers) as p:
            res = p.map(build, [(base + i, split) for i in range(count)], chunksize=32)
        X = np.stack([s[0] for pair in res for s in pair])
        Y = np.stack([s[1] for pair in res for s in pair]).astype(np.float32)
        S = np.array([s[2] for pair in res for s in pair], np.int8)
        pairs = []
        for i in range(count):
            a_, b_ = 2 * i, 2 * i + 1
            if abs(Y[a_, 9] - Y[b_, 9]) > 0.08:
                pairs.append((a_, b_) if Y[a_, 9] > Y[b_, 9] else (b_, a_))
        np.savez_compressed(os.path.join(a.out, f"{split}.npz"), X=X, Y=Y, style=S, pairs=np.array(pairs, np.int32))
        print(f"{split}: {len(X)} samples, {len(pairs)} preference pairs, mean overall {Y[:, 9].mean():.3f}, {time.time() - t0:.0f}s")
        if a.previews and split == "train":
            from PIL import Image
            pv = os.path.join(a.out, "previews")
            os.makedirs(pv, exist_ok=True)
            for i in range(min(a.previews, len(X))):
                Image.fromarray(X[i]).resize((480, 300), Image.NEAREST).save(os.path.join(pv, f"{i:03d}_{STYLES[S[i]]}_{Y[i, 9]:.2f}.png"))


if __name__ == "__main__":
    main()
