"""Ground-truth layout criteria. Python twin of src/inspector/analytic.rs.

The Inspector CNN is trained to predict these scores from the rendered
preview alone; the Rust app also uses the analytic version as its explicitly
labelled fallback when no trained model is embedded.
"""
from __future__ import annotations

import numpy as np

from fomd_render import canvas_map, item_rects, to_canvas

CRITERIA = [
    "alignment", "spacing", "balance", "group_separation", "clutter_density",
    "color_consistency", "empty_space", "label_readability", "wallpaper_obstruction", "overall",
]
WEIGHTS = np.array([0.15, 0.13, 0.13, 0.17, 0.08, 0.04, 0.10, 0.08, 0.12], np.float32)


def luma(img: np.ndarray) -> np.ndarray:
    return (0.2126 * img[..., 0] + 0.7152 * img[..., 1] + 0.0722 * img[..., 2]) / 255.0


def saliency(l: np.ndarray, r: int = 6) -> np.ndarray:
    h, w = l.shape
    ii = np.zeros((h + 1, w + 1), np.float64)
    ii[1:, 1:] = np.cumsum(np.cumsum(l, 0), 1)
    ys = np.arange(h)
    xs = np.arange(w)
    y0 = np.clip(ys - r, 0, h)[:, None]
    y1 = np.clip(ys + r + 1, 0, h)[:, None]
    x0 = np.clip(xs - r, 0, w)[None, :]
    x1 = np.clip(xs + r + 1, 0, w)[None, :]
    s = ii[y1, x1] - ii[y0, x1] - ii[y1, x0] + ii[y0, x0]
    mean = s / ((x1 - x0) * (y1 - y0))
    return np.abs(l - mean).astype(np.float32)


def largest_empty_rect(occ: np.ndarray) -> int:
    rows, cols = occ.shape
    heights = np.zeros(cols, np.int64)
    best = 0
    for y in range(rows):
        heights = np.where(occ[y], 0, heights + 1)
        stack: list[int] = []
        for x in range(cols + 1):
            hh = 0 if x == cols else heights[x]
            while stack and heights[stack[-1]] > hh:
                top = stack.pop()
                left = stack[-1] + 1 if stack else 0
                best = max(best, int(heights[top]) * (x - left))
            stack.append(x)
    return best


def score(monitor: dict, origin, cell_w: int, cell_h: int, icon_px: int, wallpaper_small: np.ndarray, items: list) -> np.ndarray:
    """items: list of (x, y, group, hue_bin, label_chars). wallpaper_small: dh x dw x 3."""
    out = np.ones(10, np.float32)
    n = len(items)
    if n == 0:
        return out
    pos = np.array([[it[0], it[1]] for it in items], np.float64)
    groups = np.array([it[2] for it in items])
    hues = np.array([it[3] for it in items])
    g = np.stack([(pos[:, 0] - origin[0]) / cell_w, (pos[:, 1] - origin[1]) / cell_h], 1).astype(np.float32)
    wl, wt, wr, wb = monitor["work"]
    cols = max((wr - origin[0]) // cell_w, 1)
    rows = max((wb - origin[1]) // cell_h, 1)

    d = g - np.round(g)
    out[0] = np.mean(np.exp(-((d[:, 0] / 0.06) ** 2 + (d[:, 1] / 0.06) ** 2) / 2.0))

    diff = g[:, None, :] - g[None, :, :]
    dist = np.sqrt((diff ** 2).sum(-1))
    np.fill_diagonal(dist, np.inf)
    nnd = dist.min(1)
    overlaps = int((nnd < 0.5).sum())
    if n > 1:
        c = np.minimum(nnd, 3.0)
        mean = c.mean()
        cv = np.sqrt(((c - mean) ** 2).mean()) / mean if mean > 0 else 1.0
        out[1] = np.clip(c, 0, 1).mean() * (1.0 - 0.5 * min(max(cv, 0.0), 1.0))

    cells = np.round(g).astype(np.int64)
    bbox = max((cells[:, 0].max() - cells[:, 0].min() + 1) * (cells[:, 1].max() - cells[:, 1].min() + 1), 1)
    comp = min(max(n / bbox / 0.6, 0.0), 1.0)
    _, counts = np.unique(cells[:, 0], return_counts=True)
    hm = counts.mean()
    hcv = np.sqrt(((counts - hm) ** 2).mean()) / max(hm, 1e-6)
    gap_edge = min(cells[:, 0].min(), cols - 1 - cells[:, 0].max())
    anchor = 1.0 - min(max(gap_edge / (cols * 0.25), 0.0), 1.0)
    span = (cells[:, 0].max() - cells[:, 0].min() + 1) / max(cols, 1)
    foot = 1.0 - min(max((span - 0.45) / 0.45, 0.0), 1.0)
    out[2] = 0.35 * comp + 0.2 * (1.0 - min(max(hcv, 0.0), 1.0)) + 0.25 * anchor + 0.2 * foot

    if len(set(groups.tolist())) >= 2:
        cheb = np.abs(diff).max(-1)
        np.fill_diagonal(cheb, np.inf)
        same_mask = groups[:, None] == groups[None, :]
        same = np.where(same_mask, cheb, np.inf).min(1)
        other = np.where(~same_mask, cheb, np.inf).min(1)
        same = np.where(np.isinf(same), 1.0, same)
        out[3] = np.clip(other - same, 0, 1).mean()

    density = n / (cols * rows)
    out[4] = min(max(1.0 - max(density - 0.2, 0.0) / 0.6, 0.0), 1.0) * (1.0 - overlaps / n)

    cheb = np.abs(diff).max(-1)
    iu = np.triu_indices(n, 1)
    sel = (groups[iu[0]] == groups[iu[1]]) & (cheb[iu] <= 1.2)
    if sel.any():
        a, b = hues[iu[0][sel]], hues[iu[1][sel]]
        sim = np.where(a == b, 1.0, np.where((a == 8) | (b == 8) | ((a + 1) % 8 == b) | ((b + 1) % 8 == a), 0.5, 0.0))
        out[5] = sim.mean()

    occ = np.zeros((rows, cols), bool)
    ok = (cells[:, 0] >= 0) & (cells[:, 1] >= 0) & (cells[:, 0] < cols) & (cells[:, 1] < rows)
    occ[cells[ok, 1], cells[ok, 0]] = True
    free = int((~occ).sum())
    if free > 0:
        out[6] = min(largest_empty_rect(occ) / (free * 0.6), 1.0)

    fl, ft, fr, fb = monitor["full"]
    m = canvas_map(max(fr - fl, 1), max(fb - ft, 1))
    _, offx, offy, dw, dh = m
    L = luma(wallpaper_small.astype(np.float32))
    wh, ww = L.shape
    dpi = max(monitor.get("dpi", 96), 96) / 96.0
    rects = []
    for it in items:
        ir, lr = item_rects(int(it[0]) - fl, int(it[1]) - ft, cell_w, icon_px, it[4], dpi)
        rects.append((to_canvas(m, *ir), to_canvas(m, *lr)))

    acc = 0.0
    for i, (_, lr) in enumerate(rects):
        x0, y0, x1, y1 = lr[0] - offx, lr[1] - offy, lr[2] - offx, lr[3] - offy
        sub = L[max(y0, 0):max(min(y1, wh), 0), max(x0, 0):max(min(x1, ww), 0)]
        lv = float(sub.mean()) if sub.size else 0.0
        ratio = 1.05 / (lv + 0.05)
        r = min(max((ratio - 1.2) / 2.0, 0.0), 1.0)
        for j, (ir, _) in enumerate(rects):
            if j != i and lr[0] < ir[2] and ir[0] < lr[2] and lr[1] < ir[3] and ir[1] < lr[3]:
                r *= 0.3
                break
        acc += r
    out[7] = acc / n

    sal = saliency(L)
    total = float(sal.sum())
    if total > 1e-3 * ww * wh:
        mask = np.zeros_like(L, bool)
        for ir, _ in rects:
            x0, y0, x1, y1 = ir[0] - offx, ir[1] - offy, ir[2] - offx, ir[3] - offy
            mask[max(y0, 0):max(min(y1, wh), 0), max(x0, 0):max(min(x1, ww), 0)] = True
        covered = float(sal[mask].sum())
        area_frac = mask.mean()
        out[8] = 1.0 - min(max((covered / total - area_frac) / 0.15, 0.0), 1.0)

    overall = float((WEIGHTS * out[:9]).sum()) * (1.0 - overlaps / n)
    out[9] = min(max(overall, 0.0), 1.0)
    return out
