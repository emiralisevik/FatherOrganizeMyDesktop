//! Deterministic layout generation: places pinned items and groups on the
//! desktop grid, with visual gaps between groups. The Inspector's feedback is
//! translated into parameter changes by [`adjust`]; nothing here is random.

use crate::types::{Monitor, Point, Rect, Size, ViewInfo};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Flow {
    /// Groups are blocks of columns, filled top to bottom.
    Columns,
    /// Groups are horizontal bands, filled left to right.
    Rows,
    /// Fences-style: each group is a compact rectangle; rectangles stack down a
    /// band next to the anchored edge, then the next band starts beside it.
    Blocks,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Anchor {
    /// Left edge (Columns) / top edge (Rows).
    Start,
    /// Right edge (Columns) / bottom edge (Rows).
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SortKey {
    Name,
    Usage,
    Color,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GroupOrder {
    Priority,
    Largest,
    Alphabetical,
}

/// Region to keep clear, in fractions of the primary monitor work area.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct FracRect {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayoutParams {
    pub flow: Flow,
    pub anchor: Anchor,
    pub group_gap: i32,
    /// Max cells along the fill direction per column/row of a group (0 = whole screen).
    pub max_run: i32,
    pub sort: SortKey,
    pub order: GroupOrder,
    /// Groups with at most this many items are merged into one "Miscellaneous" group.
    pub merge_small: usize,
    pub avoid: Option<FracRect>,
    /// Distribute groups across monitors instead of filling the primary first.
    pub spread_monitors: bool,
    /// Empty cells kept from the anchored edge.
    pub margin: i32,
    /// Most sections a desktop gets; extra small groups merge into "Other".
    #[serde(default = "default_max_groups")]
    pub max_groups: usize,
}

fn default_max_groups() -> usize {
    6
}

impl Default for LayoutParams {
    fn default() -> Self {
        LayoutParams {
            flow: Flow::Blocks,
            anchor: Anchor::Start,
            group_gap: 1,
            max_run: 4,
            sort: SortKey::Name,
            order: GroupOrder::Priority,
            merge_small: 0,
            avoid: None,
            spread_monitors: false,
            margin: 0,
            max_groups: 6,
        }
    }
}

impl LayoutParams {
    /// Base strategies used for "Nope. Do it again." (index wraps).
    pub fn strategy(i: usize) -> LayoutParams {
        let base = LayoutParams::default();
        match i % 6 {
            0 => base,
            1 => LayoutParams { max_run: 5, order: GroupOrder::Largest, ..base },
            2 => LayoutParams { sort: SortKey::Color, max_run: 3, ..base },
            3 => LayoutParams { anchor: Anchor::End, ..base },
            4 => LayoutParams { sort: SortKey::Usage, max_run: 6, max_groups: 4, ..base },
            _ => LayoutParams { flow: Flow::Columns, max_run: 0, max_groups: 4, ..base },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayoutItem {
    /// Parsing name of the item as it will exist after file operations.
    pub key: String,
    pub name: String,
    pub hue_bin: usize,
    pub usage: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub key: String,
    pub title: String,
    pub items: Vec<LayoutItem>,
    /// Lower = placed earlier under GroupOrder::Priority.
    pub priority: i32,
}

/// One monitor's grid in desktop-view coordinates.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MonitorGrid {
    pub monitor: Monitor,
    pub origin: Point,
    pub cols: i32,
    pub rows: i32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Grid {
    pub cell: Size,
    pub icon_px: i32,
    pub monitors: Vec<MonitorGrid>,
}

impl Grid {
    /// Builds the grid, inferring the grid origin from existing icon positions
    /// (most common residual modulo the spacing), so placements land on Explorer's grid.
    pub fn from_view(info: &ViewInfo, existing: &[Point]) -> Grid {
        let cell = Size { w: info.spacing.w.max(16), h: info.spacing.h.max(16) };
        let mut monitors: Vec<Monitor> = info.monitors.clone();
        monitors.sort_by_key(|m| (!m.primary, m.full.left, m.full.top));
        let grids = monitors
            .into_iter()
            .map(|m| {
                let mut rx: HashMap<i32, usize> = HashMap::new();
                let mut ry: HashMap<i32, usize> = HashMap::new();
                for p in existing.iter().filter(|p| m.work.contains(**p)) {
                    *rx.entry((p.x - m.work.left).rem_euclid(cell.w)).or_default() += 1;
                    *ry.entry((p.y - m.work.top).rem_euclid(cell.h)).or_default() += 1;
                }
                let mode = |h: &HashMap<i32, usize>, d: i32| h.iter().max_by_key(|(k, v)| (**v, -**k)).map(|(k, _)| *k).unwrap_or(d);
                let ox = mode(&rx, 0);
                let oy = mode(&ry, 2.min(cell.h - 1));
                let origin = Point::new(m.work.left + ox, m.work.top + oy);
                let cols = ((m.work.right - origin.x) / cell.w).max(0);
                let rows = ((m.work.bottom - origin.y) / cell.h).max(0);
                MonitorGrid { monitor: m, origin, cols, rows }
            })
            .collect();
        Grid { cell, icon_px: info.icon_px, monitors: grids }
    }

    pub fn cell_pos(&self, m: usize, c: i32, r: i32) -> Point {
        let g = &self.monitors[m];
        Point::new(g.origin.x + c * self.cell.w, g.origin.y + r * self.cell.h)
    }

    /// Cell that contains a point (if on some monitor grid).
    pub fn cell_of(&self, p: Point) -> Option<(usize, i32, i32)> {
        for (i, g) in self.monitors.iter().enumerate() {
            if g.monitor.work.contains(p) {
                let c = (p.x - g.origin.x + self.cell.w / 2).div_euclid(self.cell.w);
                let r = (p.y - g.origin.y + self.cell.h / 2).div_euclid(self.cell.h);
                return Some((i, c.clamp(0, g.cols.max(1) - 1), r.clamp(0, g.rows.max(1) - 1)));
            }
        }
        None
    }

    pub fn item_rect(&self, p: Point) -> Rect {
        Rect::new(p.x, p.y, p.x + self.cell.w, p.y + self.cell.h)
    }

    pub fn total_cells(&self) -> i64 {
        self.monitors.iter().map(|g| g.cols as i64 * g.rows as i64).sum()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    pub positions: Vec<(String, Point)>,
    /// Group key → item keys, in placement order (for Inspector group checks).
    pub groups: Vec<(String, Vec<String>)>,
    pub params: LayoutParams,
    /// Notes about degradations applied to make things fit.
    pub notes: Vec<String>,
}

impl Layout {
    /// Order-independent fingerprint used to avoid showing the same arrangement twice.
    pub fn fingerprint(&self) -> u64 {
        let mut v: Vec<String> = self.positions.iter().map(|(k, p)| format!("{k}@{},{}", p.x, p.y)).collect();
        v.sort();
        crate::util::fnv1a64(v.join("|").as_bytes())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayoutError {
    NoRoom { needed: usize, available: usize },
    NoMonitors,
}

impl std::fmt::Display for LayoutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LayoutError::NoRoom { needed, available } => write!(f, "not enough desktop space: need {needed} cells, {available} free"),
            LayoutError::NoMonitors => write!(f, "no monitors reported by the desktop"),
        }
    }
}

pub struct LayoutInput<'a> {
    pub grid: &'a Grid,
    pub pinned: &'a [LayoutItem],
    pub groups: &'a [Group],
    /// Positions of items FOMD leaves where they are.
    pub fixed: &'a [Point],
}

fn sort_items(items: &mut [LayoutItem], key: SortKey) {
    match key {
        SortKey::Name => items.sort_by_key(|a| a.name.to_lowercase()),
        SortKey::Usage => items.sort_by(|a, b| b.usage.partial_cmp(&a.usage).unwrap().then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))),
        SortKey::Color => items.sort_by(|a, b| a.hue_bin.cmp(&b.hue_bin).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))),
    }
}

/// Merges tiny groups and orders/sorts according to params.
pub fn prepare_groups(groups: &[Group], p: &LayoutParams) -> Vec<Group> {
    let mut out: Vec<Group> = Vec::new();
    let mut misc: Vec<LayoutItem> = Vec::new();
    for g in groups {
        if g.items.is_empty() {
            continue;
        }
        if p.merge_small > 0 && g.items.len() <= p.merge_small && g.priority > 0 && groups.len() > 2 {
            misc.extend(g.items.iter().cloned());
        } else {
            out.push(g.clone());
        }
    }
    if !misc.is_empty() {
        if let Some(existing) = out.iter_mut().find(|g| g.key.ends_with("misc_app") || g.key.ends_with("misc_file") || g.key == "merged:misc") {
            existing.items.extend(misc);
        } else {
            out.push(Group { key: "merged:misc".into(), title: "Miscellaneous".into(), items: misc, priority: 100 });
        }
    }
    // A one-icon "section" is just noise: in block layouts, lone icons share one block.
    if p.flow == Flow::Blocks && out.iter().filter(|g| g.items.len() == 1).count() >= 2 {
        let (lone, keep): (Vec<Group>, Vec<Group>) = std::mem::take(&mut out).into_iter().partition(|g| g.items.len() == 1);
        out = keep;
        let items: Vec<LayoutItem> = lone.into_iter().flat_map(|g| g.items).collect();
        if let Some(m) = out.iter_mut().find(|g| g.key == "merged:misc") {
            m.items.extend(items);
        } else {
            out.push(Group { key: "merged:misc".into(), title: "Other".into(), items, priority: 100 });
        }
    }
    // Fences-style desktops have a handful of sections: fold the smallest extras into "Other".
    let cap = p.max_groups.max(2);
    if out.len() > cap {
        out.sort_by(|a, b| b.items.len().cmp(&a.items.len()).then(a.priority.cmp(&b.priority)));
        let extra: Vec<Group> = out.split_off(cap - 1);
        let mut items: Vec<LayoutItem> = extra.into_iter().flat_map(|g| g.items).collect();
        if let Some(m) = out.iter_mut().find(|g| g.key == "merged:misc") {
            m.items.append(&mut items);
        } else {
            out.push(Group { key: "merged:misc".into(), title: "Other".into(), items, priority: 100 });
        }
    }
    for g in out.iter_mut() {
        sort_items(&mut g.items, p.sort);
    }
    match p.order {
        GroupOrder::Priority => out.sort_by(|a, b| a.priority.cmp(&b.priority).then(b.items.len().cmp(&a.items.len())).then(a.title.cmp(&b.title))),
        GroupOrder::Largest => out.sort_by(|a, b| b.items.len().cmp(&a.items.len()).then(a.title.cmp(&b.title))),
        GroupOrder::Alphabetical => out.sort_by_key(|a| a.title.to_lowercase()),
    }
    out
}

struct Cursor {
    monitor: usize,
    major: i32,
}

/// Generates a layout. Degrades gap/run constraints if the desktop is too small,
/// recording a note for each degradation.
pub fn generate(input: &LayoutInput, params: &LayoutParams) -> Result<Layout, LayoutError> {
    if input.grid.monitors.is_empty() {
        return Err(LayoutError::NoMonitors);
    }
    let mut p = params.clone();
    let mut notes = Vec::new();
    loop {
        match try_generate(input, &p) {
            Ok(mut l) => {
                l.notes = notes;
                return Ok(l);
            }
            Err(e) => {
                if p.avoid.is_some() {
                    p.avoid = None;
                    notes.push("ignored wallpaper avoid-zone to make room".into());
                } else if p.group_gap > 0 {
                    p.group_gap -= 1;
                    notes.push(format!("reduced group gap to {}", p.group_gap));
                } else if p.max_run != 0 {
                    p.max_run = 0;
                    notes.push("removed column height limit".into());
                } else if p.margin > 0 {
                    p.margin = 0;
                    notes.push("removed edge margin".into());
                } else {
                    return Err(e);
                }
            }
        }
    }
}

fn try_generate(input: &LayoutInput, p: &LayoutParams) -> Result<Layout, LayoutError> {
    if p.flow == Flow::Blocks {
        return try_blocks(input, p);
    }
    let grid = input.grid;
    let mut blocked: HashSet<(usize, i32, i32)> = HashSet::new();
    for fp in input.fixed {
        if let Some(c) = grid.cell_of(*fp) {
            blocked.insert(c);
        }
    }
    if let Some(a) = p.avoid {
        let g = &grid.monitors[0];
        let w = g.monitor.work;
        for c in 0..g.cols {
            for r in 0..g.rows {
                let pos = grid.cell_pos(0, c, r);
                let fx = (pos.x - w.left) as f32 / w.width().max(1) as f32;
                let fy = (pos.y - w.top) as f32 / w.height().max(1) as f32;
                let fx1 = fx + grid.cell.w as f32 / w.width().max(1) as f32;
                let fy1 = fy + grid.cell.h as f32 / w.height().max(1) as f32;
                if fx < a.x1 && fx1 > a.x0 && fy < a.y1 && fy1 > a.y0 {
                    blocked.insert((0, c, r));
                }
            }
        }
    }
    let groups = prepare_groups(input.groups, p);
    let mut all: Vec<(String, Vec<LayoutItem>)> = Vec::new();
    if !input.pinned.is_empty() {
        all.push(("pinned".into(), input.pinned.to_vec()));
    }
    for g in &groups {
        all.push((g.key.clone(), g.items.clone()));
    }
    let needed: usize = all.iter().map(|(_, v)| v.len()).sum();
    let available = grid.total_cells() as usize - blocked.len().min(grid.total_cells() as usize);
    if needed > available {
        return Err(LayoutError::NoRoom { needed, available });
    }

    // dims along (major, minor) for each monitor.
    let dims = |m: usize| -> (i32, i32) {
        let g = &grid.monitors[m];
        match p.flow {
            Flow::Columns | Flow::Blocks => (g.cols, g.rows),
            Flow::Rows => (g.rows, g.cols),
        }
    };
    let to_cell = |m: usize, major: i32, minor: i32| -> (i32, i32) {
        let (nmaj, _) = dims(m);
        let maj = match p.anchor {
            Anchor::Start => major,
            Anchor::End => nmaj - 1 - major,
        };
        match p.flow {
            Flow::Columns | Flow::Blocks => (maj, minor),
            Flow::Rows => (minor, maj),
        }
    };

    let mut positions = Vec::with_capacity(needed);
    let mut out_groups = Vec::new();
    let nmon = grid.monitors.len();
    let mut cur = Cursor { monitor: 0, major: p.margin };
    for (gi, (key, items)) in all.iter().enumerate() {
        if p.spread_monitors && nmon > 1 && gi > 0 {
            // round-robin groups over monitors; each monitor keeps its own cursor via recompute
            let target = gi % nmon;
            if target != cur.monitor {
                cur = Cursor { monitor: target, major: next_free_major(&positions, grid, target, p, &dims, &to_cell) };
            }
        }
        let (_, nmin) = dims(cur.monitor);
        let run = if p.max_run > 0 { p.max_run.min(nmin) } else { nmin };
        let mut placed: Vec<String> = Vec::new();
        let mut idx = 0;
        let mut minor = 0;
        while idx < items.len() {
            let (nmaj, nmin) = dims(cur.monitor);
            let run_here = run.min(nmin);
            if cur.major >= nmaj {
                // next monitor
                cur.monitor += 1;
                if cur.monitor >= nmon {
                    return Err(LayoutError::NoRoom { needed, available: positions.len() });
                }
                cur.major = next_free_major(&positions, grid, cur.monitor, p, &dims, &to_cell);
                minor = 0;
                continue;
            }
            if minor >= run_here {
                cur.major += 1;
                minor = 0;
                continue;
            }
            let (c, r) = to_cell(cur.monitor, cur.major, minor);
            minor += 1;
            if blocked.contains(&(cur.monitor, c, r)) {
                continue;
            }
            blocked.insert((cur.monitor, c, r));
            positions.push((items[idx].key.clone(), grid.cell_pos(cur.monitor, c, r)));
            placed.push(items[idx].key.clone());
            idx += 1;
        }
        out_groups.push((key.clone(), placed));
        cur.major += 1 + p.group_gap;
    }
    Ok(Layout { positions, groups: out_groups, params: p.clone(), notes: vec![] })
}

fn blocked_cells(input: &LayoutInput, p: &LayoutParams) -> HashSet<(usize, i32, i32)> {
    let grid = input.grid;
    let mut blocked = HashSet::new();
    for fp in input.fixed {
        if let Some(c) = grid.cell_of(*fp) {
            blocked.insert(c);
        }
    }
    if let Some(a) = p.avoid {
        let g = &grid.monitors[0];
        let w = g.monitor.work;
        for c in 0..g.cols {
            for r in 0..g.rows {
                let pos = grid.cell_pos(0, c, r);
                let fx = (pos.x - w.left) as f32 / w.width().max(1) as f32;
                let fy = (pos.y - w.top) as f32 / w.height().max(1) as f32;
                let fx1 = fx + grid.cell.w as f32 / w.width().max(1) as f32;
                let fy1 = fy + grid.cell.h as f32 / w.height().max(1) as f32;
                if fx < a.x1 && fx1 > a.x0 && fy < a.y1 && fy1 > a.y0 {
                    blocked.insert((0, c, r));
                }
            }
        }
    }
    blocked
}

/// Shelf-packs each group as a compact rectangle (column-major inside), stacked
/// down a band from the anchored edge with `group_gap` empty rows/columns between.
fn try_blocks(input: &LayoutInput, p: &LayoutParams) -> Result<Layout, LayoutError> {
    let grid = input.grid;
    let mut blocked = blocked_cells(input, p);
    let groups = prepare_groups(input.groups, p);
    let mut all: Vec<(String, Vec<LayoutItem>)> = Vec::new();
    if !input.pinned.is_empty() {
        all.push(("pinned".into(), input.pinned.to_vec()));
    }
    for g in &groups {
        all.push((g.key.clone(), g.items.clone()));
    }
    let needed: usize = all.iter().map(|(_, v)| v.len()).sum();
    let gap = p.group_gap.max(0);
    let mut positions = Vec::with_capacity(needed);
    let mut out_groups = Vec::new();
    let (mut m, mut band_x, mut band_w, mut row) = (0usize, p.margin, 0i32, 0i32);
    for (key, items) in &all {
        let n = items.len() as i32;
        let mut placed = false;
        while !placed {
            if m >= grid.monitors.len() {
                return Err(LayoutError::NoRoom { needed, available: positions.len() });
            }
            let g = &grid.monitors[m];
            let max_h = if p.max_run > 0 { p.max_run } else { g.rows };
            // near-square: fewest columns that respect max_h, then the fewest rows for those columns
            let w0 = (n + max_h.min(g.rows).max(1) - 1) / max_h.min(g.rows).max(1);
            let h = ((n + w0 - 1) / w0).max(1);
            let w = (n + h - 1) / h;
            if band_x + w > g.cols {
                m += 1;
                band_x = 0;
                band_w = 0;
                row = 0;
                continue;
            }
            if row + h > g.rows {
                if band_w == 0 {
                    band_x += 1; // nothing fits in this band (blocked cells); slide over
                } else {
                    band_x += band_w + gap;
                }
                band_w = 0;
                row = 0;
                continue;
            }
            let col = |c: i32| match p.anchor {
                Anchor::Start => c,
                Anchor::End => g.cols - 1 - c,
            };
            let free = (0..w).all(|dc| (0..h).all(|dr| !blocked.contains(&(m, col(band_x + dc), row + dr))));
            if !free {
                row += 1;
                continue;
            }
            let mut keys = Vec::new();
            for (i, it) in items.iter().enumerate() {
                let (dc, dr) = (i as i32 / h, i as i32 % h);
                let c = col(band_x + dc);
                blocked.insert((m, c, row + dr));
                positions.push((it.key.clone(), grid.cell_pos(m, c, row + dr)));
                keys.push(it.key.clone());
            }
            out_groups.push((key.clone(), keys));
            band_w = band_w.max(w);
            row += h + gap;
            placed = true;
        }
    }
    Ok(Layout { positions, groups: out_groups, params: p.clone(), notes: vec![] })
}

fn next_free_major(
    positions: &[(String, Point)],
    grid: &Grid,
    m: usize,
    p: &LayoutParams,
    dims: &dyn Fn(usize) -> (i32, i32),
    to_cell: &dyn Fn(usize, i32, i32) -> (i32, i32),
) -> i32 {
    let (nmaj, _) = dims(m);
    let used: HashSet<(i32, i32)> = positions
        .iter()
        .filter_map(|(_, pt)| grid.cell_of(*pt))
        .filter(|(mm, _, _)| *mm == m)
        .map(|(_, c, r)| (c, r))
        .collect();
    let mut last = -1;
    for maj in 0..nmaj {
        let (c, r) = to_cell(m, maj, 0);
        let _ = r;
        let any = used.iter().any(|(uc, ur)| match p.flow {
            Flow::Columns | Flow::Blocks => *uc == c,
            Flow::Rows => *ur == to_cell(m, maj, 0).1,
        });
        if any {
            last = maj;
        }
    }
    if last < 0 {
        p.margin
    } else {
        last + 1 + p.group_gap
    }
}

/// Inspector feedback, as consumed by the layout engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Suggestion {
    WidenGroupGaps,
    TightenGroups,
    MoveAwayFromWallpaperSubject,
    SortByColor,
    MergeTinyGroups,
    ShortenColumns,
    SwitchFlow,
    UseOtherMonitors,
    SnapToGrid,
    MoveToCalmerArea,
}

/// Applies the Inspector's suggestions. Guaranteed to return params that differ
/// from the input (falls back to the next base strategy if nothing changed).
pub fn adjust(p: &LayoutParams, suggestions: &[Suggestion], avoid_hint: Option<FracRect>, attempt: usize) -> LayoutParams {
    let mut n = p.clone();
    for s in suggestions {
        match s {
            Suggestion::WidenGroupGaps => n.group_gap = (n.group_gap + 1).min(3),
            Suggestion::TightenGroups => n.group_gap = (n.group_gap - 1).max(0),
            Suggestion::MoveAwayFromWallpaperSubject => {
                if let Some(a) = avoid_hint {
                    n.avoid = Some(a);
                } else {
                    n.anchor = match n.anchor {
                        Anchor::Start => Anchor::End,
                        Anchor::End => Anchor::Start,
                    };
                }
            }
            Suggestion::SortByColor => n.sort = SortKey::Color,
            Suggestion::MergeTinyGroups => n.merge_small = (n.merge_small + 1).min(3),
            Suggestion::ShortenColumns => n.max_run = if n.max_run == 0 { 8 } else { (n.max_run - 2).max(4) },
            Suggestion::SwitchFlow => {
                n.flow = match n.flow {
                    Flow::Blocks => Flow::Columns,
                    Flow::Columns => Flow::Rows,
                    Flow::Rows => Flow::Blocks,
                }
            }
            Suggestion::UseOtherMonitors => n.spread_monitors = true,
            Suggestion::SnapToGrid => n.margin = (n.margin + 1).min(1),
            Suggestion::MoveToCalmerArea => {
                n.anchor = match n.anchor {
                    Anchor::Start => Anchor::End,
                    Anchor::End => Anchor::Start,
                }
            }
        }
    }
    if n == *p {
        let mut s = LayoutParams::strategy(attempt + 1);
        s.avoid = avoid_hint.or(p.avoid);
        if s == *p {
            s.group_gap = (p.group_gap + 1) % 3;
        }
        return s;
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> Grid {
        let mon = Monitor { full: Rect::new(0, 0, 1920, 1080), work: Rect::new(0, 0, 1920, 1040), primary: true, dpi: 96 };
        let info = ViewInfo { spacing: Size { w: 75, h: 100 }, icon_px: 48, auto_arrange: false, snap_to_grid: true, icons_hidden: false, monitors: vec![mon] };
        Grid::from_view(&info, &[])
    }

    fn items(prefix: &str, n: usize) -> Vec<LayoutItem> {
        (0..n).map(|i| LayoutItem { key: format!("{prefix}{i}"), name: format!("{prefix}{i}"), hue_bin: i % 9, usage: 0.0 }).collect()
    }

    #[test]
    fn groups_are_separated_and_unique() {
        let g = grid();
        let groups = vec![
            Group { key: "a".into(), title: "A".into(), items: items("a", 12), priority: 1 },
            Group { key: "b".into(), title: "B".into(), items: items("b", 3), priority: 2 },
        ];
        let cols = LayoutParams { flow: Flow::Columns, max_run: 0, ..LayoutParams::default() };
        let l = generate(&LayoutInput { grid: &g, pinned: &items("p", 1), groups: &groups, fixed: &[] }, &cols).unwrap();
        assert_eq!(l.positions.len(), 16);
        let set: HashSet<Point> = l.positions.iter().map(|x| x.1).collect();
        assert_eq!(set.len(), 16);
        // group a's columns and group b's columns are separated by at least one empty column
        let col = |k: &str| l.positions.iter().find(|x| x.0 == k).unwrap().1.x / 75;
        assert!(col("b0") - col("a11") >= 2);
    }

    #[test]
    fn blocks_are_compact_and_left_anchored() {
        let g = grid();
        // ten groups, most of them tiny, like a real messy desktop
        let sizes = [9usize, 6, 4, 3, 1, 1, 1, 1, 2, 1];
        let groups: Vec<Group> = sizes
            .iter()
            .enumerate()
            .map(|(i, n)| Group { key: format!("g{i}"), title: format!("G{i}"), items: items(&format!("g{i}_"), *n), priority: i as i32 })
            .collect();
        let l = generate(&LayoutInput { grid: &g, pinned: &items("p", 1), groups: &groups, fixed: &[] }, &LayoutParams::default()).unwrap();
        let total: usize = sizes.iter().sum::<usize>() + 1;
        assert_eq!(l.positions.len(), total);
        let set: HashSet<Point> = l.positions.iter().map(|x| x.1).collect();
        assert_eq!(set.len(), total, "no two items share a cell");
        // at most 6 sections (+ pinned), and the whole thing uses well under half the screen width
        assert!(l.groups.len() <= 7, "{} groups", l.groups.len());
        let max_x = l.positions.iter().map(|x| x.1.x).max().unwrap();
        assert!(max_x < 1920 / 2, "layout spans {max_x}px of 1920");
        // blocks never exceed max_run rows
        let max_y = l.positions.iter().map(|x| x.1.y).max().unwrap();
        assert!(max_y < 1040);
        for (_, keys) in &l.groups {
            let rows: HashSet<i32> = keys.iter().map(|k| l.positions.iter().find(|x| &x.0 == k).unwrap().1.y).collect();
            assert!(rows.len() <= 4);
        }
    }

    #[test]
    fn fixed_items_are_avoided() {
        let g = grid();
        let fixed = vec![g.cell_pos(0, 0, 0)];
        let groups = vec![Group { key: "a".into(), title: "A".into(), items: items("a", 3), priority: 1 }];
        let l = generate(&LayoutInput { grid: &g, pinned: &[], groups: &groups, fixed: &fixed }, &LayoutParams::default()).unwrap();
        assert!(l.positions.iter().all(|(_, p)| *p != fixed[0]));
    }

    #[test]
    fn no_room_degrades_then_errors() {
        let g = grid();
        let cells = g.total_cells() as usize;
        let groups = vec![Group { key: "a".into(), title: "A".into(), items: items("a", cells + 1), priority: 1 }];
        assert!(generate(&LayoutInput { grid: &g, pinned: &[], groups: &groups, fixed: &[] }, &LayoutParams::default()).is_err());
    }

    #[test]
    fn adjust_always_changes() {
        let p = LayoutParams::default();
        for i in 0..6 {
            assert_ne!(adjust(&p, &[], None, i), p);
        }
        assert_eq!(adjust(&p, &[Suggestion::WidenGroupGaps], None, 0).group_gap, 2);
    }
}
