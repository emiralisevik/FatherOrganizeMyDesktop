//! Mandatory deterministic geometry checks. A candidate that fails any of
//! these is never applied, whatever the model thinks of it.

use crate::types::{Monitor, Point, Rect};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "code")]
pub enum GeometryIssue {
    Overlap { a: String, b: String },
    OutOfBounds { item: String },
    Inaccessible { item: String },
    Missing { item: String },
    DuplicatePosition { item: String },
}

pub struct GeoItem<'a> {
    pub key: &'a str,
    pub pos: Point,
}

/// `planned` = keys that must have a position; `items` = everything visible on the desktop.
pub fn check(items: &[GeoItem], planned: &[String], monitors: &[Monitor], cell_w: i32, cell_h: i32, icon_px: i32) -> Vec<GeometryIssue> {
    let mut issues = Vec::new();
    for k in planned {
        if !items.iter().any(|i| i.key == k) {
            issues.push(GeometryIssue::Missing { item: k.clone() });
        }
    }
    // icon bitmap box: what the user must be able to see and click
    let icon_box = |p: Point| {
        let x0 = p.x + (cell_w - icon_px) / 2;
        Rect::new(x0, p.y + 2, x0 + icon_px, p.y + 2 + icon_px)
    };
    for it in items {
        let b = icon_box(it.pos);
        if monitors.iter().any(|m| m.work.contains_rect(&b)) {
            continue;
        }
        if monitors.iter().any(|m| m.full.intersects(&b)) {
            issues.push(GeometryIssue::Inaccessible { item: it.key.to_string() });
        } else {
            issues.push(GeometryIssue::OutOfBounds { item: it.key.to_string() });
        }
    }
    // overlaps: compare cell boxes; >25% shared area means icons/labels collide
    let cell_area = (cell_w as i64 * cell_h as i64).max(1);
    let mut sorted: Vec<&GeoItem> = items.iter().collect();
    sorted.sort_by_key(|i| (i.pos.x, i.pos.y));
    for (i, a) in sorted.iter().enumerate() {
        let ra = Rect::new(a.pos.x, a.pos.y, a.pos.x + cell_w, a.pos.y + cell_h);
        for b in sorted[i + 1..].iter() {
            if b.pos.x >= a.pos.x + cell_w {
                break;
            }
            if a.pos == b.pos {
                issues.push(GeometryIssue::DuplicatePosition { item: b.key.to_string() });
                continue;
            }
            let rb = Rect::new(b.pos.x, b.pos.y, b.pos.x + cell_w, b.pos.y + cell_h);
            if ra.intersection_area(&rb) * 4 > cell_area {
                issues.push(GeometryIssue::Overlap { a: a.key.to_string(), b: b.key.to_string() });
            }
        }
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;
    fn mon() -> Vec<Monitor> {
        vec![Monitor { full: Rect::new(0, 0, 1920, 1080), work: Rect::new(0, 0, 1920, 1040), primary: true, dpi: 96 }]
    }
    #[test]
    fn detects_problems() {
        let items = vec![
            GeoItem { key: "a", pos: Point::new(0, 0) },
            GeoItem { key: "b", pos: Point::new(10, 10) },
            GeoItem { key: "c", pos: Point::new(5000, 0) },
            GeoItem { key: "d", pos: Point::new(300, 1010) },
        ];
        let issues = check(&items, &["a".into(), "zz".into()], &mon(), 75, 100, 48);
        assert!(issues.contains(&GeometryIssue::Missing { item: "zz".into() }));
        assert!(issues.iter().any(|i| matches!(i, GeometryIssue::Overlap { .. })));
        assert!(issues.contains(&GeometryIssue::OutOfBounds { item: "c".into() }));
        assert!(issues.contains(&GeometryIssue::Inaccessible { item: "d".into() }));
    }
    #[test]
    fn clean_grid_passes() {
        let items: Vec<GeoItem> = (0..5).map(|i| GeoItem { key: "x", pos: Point::new(0, i * 100) }).collect();
        assert!(check(&items, &[], &mon(), 75, 100, 48).is_empty());
    }
}
