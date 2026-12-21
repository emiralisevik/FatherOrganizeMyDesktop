//! Analytic layout scorer. Two jobs:
//! 1. it defines the ground-truth criterion scores the Inspector CNN is
//!    trained to reproduce (Python twin: `training/common/fomd_criteria.py`);
//! 2. it is the explicitly labelled RULE-BASED FALLBACK when no trained
//!    Inspector model is embedded in the build.

use crate::layout::FracRect;
use crate::preview::{canvas_map, item_rects, to_canvas, CANVAS_H, CANVAS_W};
use crate::types::{Monitor, Point, RgbImage};
use crate::util::luma;

pub const NUM_CRITERIA: usize = 10;
pub const CRITERIA: [&str; NUM_CRITERIA] = [
    "alignment",
    "spacing",
    "balance",
    "group_separation",
    "clutter_density",
    "color_consistency",
    "empty_space",
    "label_readability",
    "wallpaper_obstruction",
    "overall",
];
pub const WEIGHTS: [f32; 9] = [0.15, 0.13, 0.13, 0.17, 0.08, 0.04, 0.10, 0.08, 0.12];

pub struct ScoreItem {
    pub pos: Point,
    /// -1 for items FOMD did not arrange.
    pub group: i32,
    pub hue_bin: usize,
    pub label_chars: usize,
}

pub struct MonitorScene<'a> {
    pub monitor: &'a Monitor,
    pub origin: Point,
    pub cell_w: i32,
    pub cell_h: i32,
    pub icon_px: i32,
    /// Wallpaper already resized to the canvas content size (dw x dh).
    pub wallpaper: &'a RgbImage,
    pub items: &'a [ScoreItem],
}

fn clip01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

fn grid_coords(s: &MonitorScene, p: Point) -> (f32, f32) {
    ((p.x - s.origin.x) as f32 / s.cell_w as f32, (p.y - s.origin.y) as f32 / s.cell_h as f32)
}

pub fn score(s: &MonitorScene) -> [f32; NUM_CRITERIA] {
    let n = s.items.len();
    let mut out = [1f32; NUM_CRITERIA];
    if n == 0 {
        return out;
    }
    let g: Vec<(f32, f32)> = s.items.iter().map(|i| grid_coords(s, i.pos)).collect();
    let cols = ((s.monitor.work.right - s.origin.x) / s.cell_w).max(1);
    let rows = ((s.monitor.work.bottom - s.origin.y) / s.cell_h).max(1);

    // 1. alignment
    let mut a = 0.0;
    for (x, y) in &g {
        let dx = x - x.round();
        let dy = y - y.round();
        a += (-((dx / 0.06).powi(2) + (dy / 0.06).powi(2)) / 2.0).exp();
    }
    out[0] = a / n as f32;

    // nearest neighbours (euclidean, cell units)
    let mut nnd = vec![f32::INFINITY; n];
    let mut overlaps = 0usize;
    for i in 0..n {
        for j in 0..n {
            if i != j {
                let d = ((g[i].0 - g[j].0).powi(2) + (g[i].1 - g[j].1).powi(2)).sqrt();
                nnd[i] = nnd[i].min(d);
            }
        }
        if nnd[i] < 0.5 {
            overlaps += 1;
        }
    }
    // 2. spacing
    if n > 1 {
        let c: Vec<f32> = nnd.iter().map(|d| d.min(3.0)).collect();
        let mean = c.iter().sum::<f32>() / n as f32;
        let var = c.iter().map(|d| (d - mean).powi(2)).sum::<f32>() / n as f32;
        let cv = if mean > 0.0 { var.sqrt() / mean } else { 1.0 };
        let base = c.iter().map(|d| clip01(*d)).sum::<f32>() / n as f32;
        out[1] = base * (1.0 - 0.5 * clip01(cv));
    }

    // cells occupied (rounded)
    let cells: Vec<(i32, i32)> = g.iter().map(|(x, y)| (x.round() as i32, y.round() as i32)).collect();
    // 3. balance: compactness + even column heights
    {
        let minx = cells.iter().map(|c| c.0).min().unwrap();
        let maxx = cells.iter().map(|c| c.0).max().unwrap();
        let miny = cells.iter().map(|c| c.1).min().unwrap();
        let maxy = cells.iter().map(|c| c.1).max().unwrap();
        let bbox = ((maxx - minx + 1) * (maxy - miny + 1)).max(1) as f32;
        let comp = clip01(n as f32 / bbox / 0.6);
        let mut heights = std::collections::HashMap::new();
        for c in &cells {
            *heights.entry(c.0).or_insert(0f32) += 1.0;
        }
        let hv: Vec<f32> = heights.values().copied().collect();
        let hm = hv.iter().sum::<f32>() / hv.len() as f32;
        let hcv = (hv.iter().map(|h| (h - hm).powi(2)).sum::<f32>() / hv.len() as f32).sqrt() / hm.max(1e-6);
        let gap_edge = minx.min(cols - 1 - maxx) as f32;
        let anchor = 1.0 - clip01(gap_edge / (cols as f32 * 0.25));
        // footprint: a tidy desktop does not sprawl across the whole width
        let span = (maxx - minx + 1) as f32 / cols.max(1) as f32;
        let foot = 1.0 - clip01((span - 0.45) / 0.45);
        out[2] = 0.35 * comp + 0.2 * (1.0 - clip01(hcv)) + 0.25 * anchor + 0.2 * foot;
    }

    // 4. group separation (Chebyshev distance in cells)
    {
        let distinct: std::collections::HashSet<i32> = s.items.iter().map(|i| i.group).collect();
        if distinct.len() >= 2 {
            let mut acc = 0.0;
            for i in 0..n {
                let mut same = f32::INFINITY;
                let mut other = f32::INFINITY;
                for j in 0..n {
                    if i == j {
                        continue;
                    }
                    let d = (g[i].0 - g[j].0).abs().max((g[i].1 - g[j].1).abs());
                    if s.items[i].group == s.items[j].group {
                        same = same.min(d);
                    } else {
                        other = other.min(d);
                    }
                }
                if same.is_infinite() {
                    same = 1.0;
                }
                acc += clip01(other - same);
            }
            out[3] = acc / n as f32;
        }
    }

    // 5. clutter density
    {
        let density = n as f32 / (cols * rows) as f32;
        out[4] = clip01(1.0 - (density - 0.2).max(0.0) / 0.6) * (1.0 - overlaps as f32 / n as f32);
    }

    // 6. colour consistency among adjacent same-group items
    {
        let mut sum = 0.0;
        let mut pairs = 0;
        for i in 0..n {
            for j in i + 1..n {
                if s.items[i].group != s.items[j].group {
                    continue;
                }
                let d = (g[i].0 - g[j].0).abs().max((g[i].1 - g[j].1).abs());
                if d > 1.2 {
                    continue;
                }
                let (a, b) = (s.items[i].hue_bin, s.items[j].hue_bin);
                let sim = if a == b {
                    1.0
                } else if a == 8 || b == 8 || (a + 1) % 8 == b || (b + 1) % 8 == a {
                    0.5
                } else {
                    0.0
                };
                sum += sim;
                pairs += 1;
            }
        }
        if pairs > 0 {
            out[5] = sum / pairs as f32;
        }
    }

    // 7. empty space: largest empty rectangle / free cells
    {
        let (c, r) = (cols as usize, rows as usize);
        let mut occ = vec![false; c * r];
        for (x, y) in &cells {
            if *x >= 0 && *y >= 0 && (*x as usize) < c && (*y as usize) < r {
                occ[*y as usize * c + *x as usize] = true;
            }
        }
        let free = occ.iter().filter(|o| !**o).count();
        if free > 0 {
            let mut heights = vec![0usize; c];
            let mut best = 0usize;
            for y in 0..r {
                for x in 0..c {
                    heights[x] = if occ[y * c + x] { 0 } else { heights[x] + 1 };
                }
                // largest rectangle in histogram
                let mut stack: Vec<usize> = Vec::new();
                for x in 0..=c {
                    let h = if x == c { 0 } else { heights[x] };
                    while let Some(&top) = stack.last() {
                        if heights[top] <= h {
                            break;
                        }
                        stack.pop();
                        let left = stack.last().map(|v| v + 1).unwrap_or(0);
                        best = best.max(heights[top] * (x - left));
                    }
                    stack.push(x);
                }
            }
            out[6] = clip01(best as f32 / (free as f32 * 0.6));
        }
    }

    // 8/9 need the wallpaper on the canvas
    let w = s.monitor.full.width().max(1);
    let h = s.monitor.full.height().max(1);
    let m = canvas_map(w, h);
    let wl: Vec<f32> = (0..s.wallpaper.w * s.wallpaper.h).map(|i| luma([s.wallpaper.data[i * 3], s.wallpaper.data[i * 3 + 1], s.wallpaper.data[i * 3 + 2]])).collect();
    let ww = s.wallpaper.w as i32;
    let wh = s.wallpaper.h as i32;
    let lum_at = |cx: i32, cy: i32| -> Option<f32> {
        let x = cx - m.offx;
        let y = cy - m.offy;
        if x >= 0 && y >= 0 && x < ww && y < wh {
            Some(wl[(y * ww + x) as usize])
        } else {
            None
        }
    };
    let dpi = s.monitor.dpi.max(96) as f64 / 96.0;
    let rects: Vec<([i32; 4], [i32; 4])> = s
        .items
        .iter()
        .map(|i| {
            let rel = Point::new(i.pos.x - s.monitor.full.left, i.pos.y - s.monitor.full.top);
            let (ir, lr) = item_rects(rel, s.cell_w, s.icon_px, i.label_chars, dpi);
            let a = to_canvas(&m, ir[0], ir[1], ir[2], ir[3]);
            let b = to_canvas(&m, lr[0], lr[1], lr[2], lr[3]);
            ([a.0, a.1, a.2, a.3], [b.0, b.1, b.2, b.3])
        })
        .collect();

    // 8. label readability (white label vs. wallpaper; penalize labels over other icons)
    {
        let mut acc = 0.0;
        for (i, (_, lr)) in rects.iter().enumerate() {
            let mut sum = 0.0;
            let mut cnt = 0.0;
            for y in lr[1]..lr[3] {
                for x in lr[0]..lr[2] {
                    if let Some(l) = lum_at(x, y) {
                        sum += l;
                        cnt += 1.0;
                    }
                }
            }
            let l = if cnt > 0.0 { sum / cnt } else { 0.0 };
            let ratio = 1.05 / (l + 0.05);
            let mut r = clip01((ratio - 1.2) / 2.0);
            let hits = rects.iter().enumerate().any(|(j, (ir, _))| j != i && lr[0] < ir[2] && ir[0] < lr[2] && lr[1] < ir[3] && ir[1] < lr[3]);
            if hits {
                r *= 0.3;
            }
            acc += r;
        }
        out[7] = acc / n as f32;
    }

    // 9. wallpaper obstruction
    {
        let sal = saliency(&wl, ww as usize, wh as usize);
        let total: f32 = sal.iter().sum();
        if total > 1e-3 * (ww * wh) as f32 {
            let mut mask = vec![false; sal.len()];
            for (ir, _) in &rects {
                for y in ir[1]..ir[3] {
                    for x in ir[0]..ir[2] {
                        let (xx, yy) = (x - m.offx, y - m.offy);
                        if xx >= 0 && yy >= 0 && xx < ww && yy < wh {
                            mask[(yy * ww + xx) as usize] = true;
                        }
                    }
                }
            }
            let covered: f32 = sal.iter().zip(&mask).filter(|(_, m)| **m).map(|(v, _)| *v).sum();
            let area_frac = mask.iter().filter(|m| **m).count() as f32 / mask.len() as f32;
            out[8] = 1.0 - clip01((covered / total - area_frac) / 0.15);
        }
    }

    let mut overall: f32 = WEIGHTS.iter().zip(out.iter()).map(|(w, v)| w * v).sum();
    overall *= 1.0 - overlaps as f32 / n as f32;
    out[9] = clip01(overall);
    out
}

/// |luma - box-blurred luma| at canvas resolution.
pub fn saliency(l: &[f32], w: usize, h: usize) -> Vec<f32> {
    let r = 6i32;
    // integral image
    let mut ii = vec![0f64; (w + 1) * (h + 1)];
    for y in 0..h {
        let mut row = 0f64;
        for x in 0..w {
            row += l[y * w + x] as f64;
            ii[(y + 1) * (w + 1) + x + 1] = ii[y * (w + 1) + x + 1] + row;
        }
    }
    let mut out = vec![0f32; w * h];
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let x0 = (x - r).max(0) as usize;
            let y0 = (y - r).max(0) as usize;
            let x1 = ((x + r + 1) as usize).min(w);
            let y1 = ((y + r + 1) as usize).min(h);
            let s = ii[y1 * (w + 1) + x1] - ii[y0 * (w + 1) + x1] - ii[y1 * (w + 1) + x0] + ii[y0 * (w + 1) + x0];
            let mean = s / ((x1 - x0) * (y1 - y0)) as f64;
            out[y as usize * w + x as usize] = (l[y as usize * w + x as usize] as f64 - mean).abs() as f32;
        }
    }
    out
}

/// Region holding the most salient 15% of the wallpaper, as fractions of the work area.
pub fn salient_region(monitor: &Monitor, wallpaper: &RgbImage) -> Option<FracRect> {
    let wl: Vec<f32> = (0..wallpaper.w * wallpaper.h).map(|i| luma([wallpaper.data[i * 3], wallpaper.data[i * 3 + 1], wallpaper.data[i * 3 + 2]])).collect();
    let sal = saliency(&wl, wallpaper.w, wallpaper.h);
    let mut sorted = sal.clone();
    sorted.sort_by(|a, b| b.partial_cmp(a).unwrap());
    let total: f32 = sal.iter().sum();
    if total < 1e-3 * sal.len() as f32 {
        return None;
    }
    let cut = sorted[(sorted.len() as f32 * 0.15) as usize];
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
    let (mut sx, mut sy, mut sw) = (0f32, 0f32, 0f32);
    for y in 0..wallpaper.h {
        for x in 0..wallpaper.w {
            let v = sal[y * wallpaper.w + x];
            if v >= cut && v > 0.0 {
                sx += x as f32 * v;
                sy += y as f32 * v;
                sw += v;
            }
        }
    }
    if sw <= 0.0 {
        return None;
    }
    let (cx, cy) = (sx / sw, sy / sw);
    for y in 0..wallpaper.h {
        for x in 0..wallpaper.w {
            if sal[y * wallpaper.w + x] >= cut && (x as f32 - cx).abs() < wallpaper.w as f32 * 0.3 && (y as f32 - cy).abs() < wallpaper.h as f32 * 0.3 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    if x0 == usize::MAX {
        return None;
    }
    // wallpaper coords → monitor fraction → work-area fraction
    let fw = monitor.full.width() as f32;
    let fh = monitor.full.height() as f32;
    let to_work_x = |fx: f32| (fx * fw + monitor.full.left as f32 - monitor.work.left as f32) / monitor.work.width().max(1) as f32;
    let to_work_y = |fy: f32| (fy * fh + monitor.full.top as f32 - monitor.work.top as f32) / monitor.work.height().max(1) as f32;
    let r = FracRect {
        x0: to_work_x(x0 as f32 / wallpaper.w as f32),
        y0: to_work_y(y0 as f32 / wallpaper.h as f32),
        x1: to_work_x(x1 as f32 / wallpaper.w as f32),
        y1: to_work_y(y1 as f32 / wallpaper.h as f32),
    };
    // a "subject" that covers most of the screen cannot be avoided
    if (r.x1 - r.x0) * (r.y1 - r.y0) > 0.45 {
        return None;
    }
    let _ = (CANVAS_W, CANVAS_H);
    Some(r)
}
