//! Renders a proposed desktop into the small canvas the Inspector looks at.
//! The Python twin is `training/common/fomd_render.py`; keep them identical.
//!
//! Only the wallpaper, icons, labels and taskbar area are drawn: never any
//! application windows, because we never capture the screen at all.

use crate::types::{Monitor, Point, RgbImage};

pub const CANVAS_W: usize = 160;
pub const CANVAS_H: usize = 100;
pub const LABEL_ALPHA: f32 = 0.6;
pub const TASKBAR_RGB: [u8; 3] = [24, 24, 28];

pub struct PreviewIcon<'a> {
    pub pos: Point,
    /// 8x8 RGBA
    pub mini: &'a [u8],
    pub label_chars: usize,
}

pub struct RenderSpec<'a> {
    pub monitor: &'a Monitor,
    pub cell_w: i32,
    pub cell_h: i32,
    pub icon_px: i32,
    pub wallpaper: &'a RgbImage,
    pub icons: &'a [PreviewIcon<'a>],
}

/// Canvas geometry for a monitor: scale and letterbox offsets.
#[derive(Clone, Copy, Debug)]
pub struct CanvasMap {
    pub s: f64,
    pub offx: i32,
    pub offy: i32,
    pub dw: i32,
    pub dh: i32,
}

pub fn canvas_map(w: i32, h: i32) -> CanvasMap {
    let s = (CANVAS_W as f64 / w as f64).min(CANVAS_H as f64 / h as f64);
    let dw = (w as f64 * s + 0.5).floor() as i32;
    let dh = (h as f64 * s + 0.5).floor() as i32;
    CanvasMap { s, offx: (CANVAS_W as i32 - dw) / 2, offy: (CANVAS_H as i32 - dh) / 2, dw, dh }
}

/// Desktop-pixel rect (relative to monitor) → canvas rect, at least 1 px.
pub fn to_canvas(m: &CanvasMap, x0: i32, y0: i32, x1: i32, y1: i32) -> (i32, i32, i32, i32) {
    let cx0 = m.offx + (x0 as f64 * m.s).floor() as i32;
    let cy0 = m.offy + (y0 as f64 * m.s).floor() as i32;
    let cx1 = (m.offx + (x1 as f64 * m.s).floor() as i32).max(cx0 + 1);
    let cy1 = (m.offy + (y1 as f64 * m.s).floor() as i32).max(cy0 + 1);
    (cx0, cy0, cx1, cy1)
}

/// Icon bitmap rect and label rect in desktop pixels relative to the monitor's top-left.
pub fn item_rects(pos_rel: Point, cell_w: i32, icon_px: i32, label_chars: usize, dpi_scale: f64) -> ([i32; 4], [i32; 4]) {
    let ix0 = pos_rel.x + (cell_w - icon_px) / 2;
    let iy0 = pos_rel.y + 2;
    let ix1 = ix0 + icon_px;
    let iy1 = iy0 + icon_px;
    let char_w = (7.0 * dpi_scale).round() as i32;
    let lh = (15.0 * dpi_scale).round() as i32;
    let lw = (cell_w - 4).min(label_chars as i32 * char_w).max(char_w);
    let lx0 = pos_rel.x + (cell_w - lw) / 2;
    let ly0 = iy1 + 4;
    ([ix0, iy0, ix1, iy1], [lx0, ly0, lx0 + lw, ly0 + lh])
}

fn blend(c: &mut [u8], src: [u8; 3], a: f32) {
    for k in 0..3 {
        c[k] = (c[k] as f32 * (1.0 - a) + src[k] as f32 * a + 0.5).floor().clamp(0.0, 255.0) as u8;
    }
}

pub fn render(spec: &RenderSpec) -> RgbImage {
    let mon = spec.monitor;
    let w = mon.full.width().max(1);
    let h = mon.full.height().max(1);
    let m = canvas_map(w, h);
    let mut img = RgbImage::new(CANVAS_W, CANVAS_H, [0, 0, 0]);
    let wp = spec.wallpaper.resized(m.dw.max(1) as usize, m.dh.max(1) as usize);
    for y in 0..m.dh {
        for x in 0..m.dw {
            let (cx, cy) = (x + m.offx, y + m.offy);
            if cx >= 0 && cy >= 0 && (cx as usize) < CANVAS_W && (cy as usize) < CANVAS_H {
                img.set(cx as usize, cy as usize, wp.get(x as usize, y as usize));
            }
        }
    }
    // Taskbar / reserved areas: anything in the full rect outside the work rect.
    let work_rel = (mon.work.left - mon.full.left, mon.work.top - mon.full.top, mon.work.right - mon.full.left, mon.work.bottom - mon.full.top);
    let (wx0, wy0, wx1, wy1) = to_canvas(&m, work_rel.0, work_rel.1, work_rel.2, work_rel.3);
    for y in m.offy..m.offy + m.dh {
        for x in m.offx..m.offx + m.dw {
            if !(x >= wx0 && x < wx1 && y >= wy0 && y < wy1) && x >= 0 && y >= 0 && (x as usize) < CANVAS_W && (y as usize) < CANVAS_H {
                img.set(x as usize, y as usize, TASKBAR_RGB);
            }
        }
    }
    let dpi_scale = mon.dpi.max(96) as f64 / 96.0;
    for ic in spec.icons {
        let rel = Point::new(ic.pos.x - mon.full.left, ic.pos.y - mon.full.top);
        let (ir, lr) = item_rects(rel, spec.cell_w, spec.icon_px, ic.label_chars, dpi_scale);
        let (x0, y0, x1, y1) = to_canvas(&m, ir[0], ir[1], ir[2], ir[3]);
        for y in y0..y1 {
            for x in x0..x1 {
                if x < 0 || y < 0 || x as usize >= CANVAS_W || y as usize >= CANVAS_H {
                    continue;
                }
                let u = ((x - x0) * 8 / (x1 - x0)) as usize;
                let v = ((y - y0) * 8 / (y1 - y0)) as usize;
                let p = &ic.mini[(v * 8 + u) * 4..(v * 8 + u) * 4 + 4];
                let i = (y as usize * CANVAS_W + x as usize) * 3;
                blend(&mut img.data[i..i + 3], [p[0], p[1], p[2]], p[3] as f32 / 255.0);
            }
        }
        let (x0, y0, x1, y1) = to_canvas(&m, lr[0], lr[1], lr[2], lr[3]);
        for y in y0..y1 {
            for x in x0..x1 {
                if x < 0 || y < 0 || x as usize >= CANVAS_W || y as usize >= CANVAS_H {
                    continue;
                }
                let i = (y as usize * CANVAS_W + x as usize) * 3;
                blend(&mut img.data[i..i + 3], [255, 255, 255], LABEL_ALPHA);
            }
        }
    }
    img
}

/// CHW float tensor in 0..1 for the Inspector.
pub fn to_tensor(img: &RgbImage) -> Vec<f32> {
    let n = img.w * img.h;
    let mut t = vec![0f32; 3 * n];
    for i in 0..n {
        for c in 0..3 {
            t[c * n + i] = img.data[i * 3 + c] as f32 / 255.0;
        }
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Rect;
    #[test]
    fn renders_icons_on_wallpaper() {
        let mon = Monitor { full: Rect::new(0, 0, 1920, 1080), work: Rect::new(0, 0, 1920, 1040), primary: true, dpi: 96 };
        let wp = RgbImage::new(16, 9, [0, 0, 200]);
        let mini = vec![255u8; 256];
        let icons = [PreviewIcon { pos: Point::new(0, 0), mini: &mini, label_chars: 8 }];
        let img = render(&RenderSpec { monitor: &mon, cell_w: 75, cell_h: 100, icon_px: 48, wallpaper: &wp, icons: &icons });
        assert_eq!((img.w, img.h), (CANVAS_W, CANVAS_H));
        // letterboxed 16:9 → 160x90 with 5px bars
        assert_eq!(img.get(80, 0), [0, 0, 0]);
        assert_eq!(img.get(80, 50), [0, 0, 200]);
        assert_eq!(img.get(80, 96), [0, 0, 0]);
        assert_eq!(img.get(80, 93), TASKBAR_RGB);
        // icon pixel is white-ish
        assert_eq!(img.get(1, 6), [255, 255, 255]);
    }
}
