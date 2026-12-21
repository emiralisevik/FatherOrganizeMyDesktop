"""Preview renderer. Python twin of src/preview.rs (must match within ±1 per channel)."""
from __future__ import annotations

import math

import numpy as np

CANVAS_W = 160
CANVAS_H = 100
LABEL_ALPHA = np.float32(0.6)
TASKBAR_RGB = (24, 24, 28)


def tdiv(a: int, b: int) -> int:
    """Integer division truncating toward zero (Rust semantics)."""
    q = abs(a) // abs(b)
    return q if (a >= 0) == (b > 0) else -q


def rround(x: float) -> int:
    """Rust f64::round (half away from zero) for non-negative inputs."""
    return int(math.floor(x + 0.5))


def canvas_map(w: int, h: int):
    s = min(CANVAS_W / w, CANVAS_H / h)
    dw = int(math.floor(w * s + 0.5))
    dh = int(math.floor(h * s + 0.5))
    return s, tdiv(CANVAS_W - dw, 2), tdiv(CANVAS_H - dh, 2), dw, dh


def to_canvas(m, x0, y0, x1, y1):
    s, offx, offy, _, _ = m
    cx0 = offx + math.floor(x0 * s)
    cy0 = offy + math.floor(y0 * s)
    cx1 = max(offx + math.floor(x1 * s), cx0 + 1)
    cy1 = max(offy + math.floor(y1 * s), cy0 + 1)
    return cx0, cy0, cx1, cy1


def item_rects(rx: int, ry: int, cell_w: int, icon_px: int, label_chars: int, dpi_scale: float):
    ix0 = rx + tdiv(cell_w - icon_px, 2)
    iy0 = ry + 2
    ix1, iy1 = ix0 + icon_px, iy0 + icon_px
    char_w = rround(7.0 * dpi_scale)
    lh = rround(15.0 * dpi_scale)
    lw = max(min(cell_w - 4, label_chars * char_w), char_w)
    lx0 = rx + tdiv(cell_w - lw, 2)
    ly0 = iy1 + 4
    return (ix0, iy0, ix1, iy1), (lx0, ly0, lx0 + lw, ly0 + lh)


def resize_area(img: np.ndarray, nw: int, nh: int) -> np.ndarray:
    """Area-average resize identical to RgbImage::resized."""
    h, w = img.shape[:2]
    if (w, h) == (nw, nh):
        return img.copy()
    out = np.zeros((nh, nw, 3), np.uint8)
    for y in range(nh):
        y0 = y * h // nh
        y1 = min(max((y + 1) * h // nh, y0 + 1), h)
        for x in range(nw):
            x0 = x * w // nw
            x1 = min(max((x + 1) * w // nw, x0 + 1), w)
            block = img[y0:y1, x0:x1].reshape(-1, 3).astype(np.uint32)
            out[y, x] = (block.sum(0) // block.shape[0]).astype(np.uint8)
    return out


def _blend(region: np.ndarray, src, alpha) -> np.ndarray:
    a = np.float32(alpha)
    r = region.astype(np.float32) * (np.float32(1.0) - a) + np.asarray(src, np.float32) * a + np.float32(0.5)
    return np.clip(np.floor(r), 0, 255).astype(np.uint8)


def render(monitor: dict, cell_w: int, cell_h: int, icon_px: int, wallpaper: np.ndarray, icons: list) -> np.ndarray:
    """monitor: {"full": [l,t,r,b], "work": [...], "dpi": int}
    wallpaper: HxWx3 uint8 (any size)
    icons: list of (x, y, label_chars, mini[8,8,4] uint8) in desktop-view coordinates
    returns CANVAS_H x CANVAS_W x 3 uint8"""
    fl, ft, fr, fb = monitor["full"]
    wl, wt, wr, wb = monitor["work"]
    w, h = max(fr - fl, 1), max(fb - ft, 1)
    m = canvas_map(w, h)
    _, offx, offy, dw, dh = m
    img = np.zeros((CANVAS_H, CANVAS_W, 3), np.uint8)
    wp = resize_area(wallpaper, max(dw, 1), max(dh, 1))
    ys0, xs0 = max(offy, 0), max(offx, 0)
    img[ys0:offy + dh, xs0:offx + dw] = wp[ys0 - offy:CANVAS_H - offy, xs0 - offx:CANVAS_W - offx][: min(dh, CANVAS_H - ys0), : min(dw, CANVAS_W - xs0)]
    wx0, wy0, wx1, wy1 = to_canvas(m, wl - fl, wt - ft, wr - fl, wb - ft)
    region = np.ones((CANVAS_H, CANVAS_W), bool)
    region[:, :] = False
    region[max(offy, 0):offy + dh, max(offx, 0):offx + dw] = True
    inside = np.zeros_like(region)
    inside[max(wy0, 0):max(wy1, 0), max(wx0, 0):max(wx1, 0)] = True
    img[region & ~inside] = TASKBAR_RGB
    dpi_scale = max(monitor.get("dpi", 96), 96) / 96.0
    for (x, y, lc, mini) in icons:
        ir, lr = item_rects(x - fl, y - ft, cell_w, icon_px, lc, dpi_scale)
        x0, y0, x1, y1 = to_canvas(m, *ir)
        cx0, cy0, cx1, cy1 = max(x0, 0), max(y0, 0), min(x1, CANVAS_W), min(y1, CANVAS_H)
        if cx1 > cx0 and cy1 > cy0:
            yy = np.arange(cy0, cy1)
            xx = np.arange(cx0, cx1)
            v = (yy - y0) * 8 // (y1 - y0)
            u = (xx - x0) * 8 // (x1 - x0)
            px = mini[v[:, None], u[None, :]]  # (h, w, 4)
            a = px[..., 3:4].astype(np.float32) / np.float32(255.0)
            reg = img[cy0:cy1, cx0:cx1].astype(np.float32)
            r = reg * (np.float32(1.0) - a) + px[..., :3].astype(np.float32) * a + np.float32(0.5)
            img[cy0:cy1, cx0:cx1] = np.clip(np.floor(r), 0, 255).astype(np.uint8)
        x0, y0, x1, y1 = to_canvas(m, *lr)
        cx0, cy0, cx1, cy1 = max(x0, 0), max(y0, 0), min(x1, CANVAS_W), min(y1, CANVAS_H)
        if cx1 > cx0 and cy1 > cy0:
            img[cy0:cy1, cx0:cx1] = _blend(img[cy0:cy1, cx0:cx1], (255, 255, 255), LABEL_ALPHA)
    return img
