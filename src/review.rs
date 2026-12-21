//! The self-review loop: generate → render → inspect → adjust, up to three
//! attempts. Nothing in here touches the real desktop; candidates are judged
//! before anything is applied.

use crate::inspector::{Evaluation, Judge, Scene, SceneItem};
use crate::layout::{self, Grid, Group, Layout, LayoutItem, LayoutParams};
use crate::types::{Point, RgbImage};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub const MAX_ATTEMPTS: usize = 3;
pub const REJECT_LINE: &str = "Not quite my tempo.";
pub const FALLBACK_LINE: &str = "I've seen worse.";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Attempt {
    pub params: LayoutParams,
    pub layout: Option<Layout>,
    pub evaluation: Option<Evaluation>,
    pub fingerprint: u64,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// Attempt index that passed inspection.
    Approved(usize),
    /// Nothing passed; best geometrically safe attempt.
    BestOfRejected(usize),
    /// No safe candidate at all.
    NoSafeCandidate,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReviewOutcome {
    pub attempts: Vec<Attempt>,
    pub verdict: Verdict,
}

impl ReviewOutcome {
    pub fn chosen(&self) -> Option<&Attempt> {
        match self.verdict {
            Verdict::Approved(i) | Verdict::BestOfRejected(i) => self.attempts.get(i),
            Verdict::NoSafeCandidate => None,
        }
    }
}

/// Visual description of an item for preview rendering.
#[derive(Clone, Debug)]
pub struct Visual {
    pub hue_bin: usize,
    pub label_chars: usize,
    pub mini: Vec<u8>,
}

pub struct ReviewInput<'a> {
    pub grid: &'a Grid,
    pub pinned: &'a [LayoutItem],
    pub groups: &'a [Group],
    /// Items that stay where they are: (key, position).
    pub fixed: &'a [(String, Point)],
    pub visuals: &'a HashMap<String, Visual>,
    pub wallpapers: &'a [RgbImage],
    /// Fingerprints of arrangements already shown to the user.
    pub avoid_fingerprints: &'a HashSet<u64>,
}

pub fn build_scene_items(input: &ReviewInput, layout: &Layout) -> Vec<SceneItem> {
    let mut group_of: HashMap<&str, i32> = HashMap::new();
    for (gi, (_, keys)) in layout.groups.iter().enumerate() {
        for k in keys {
            group_of.insert(k.as_str(), gi as i32);
        }
    }
    let default_visual = Visual { hue_bin: 8, label_chars: 8, mini: vec![160u8; 256] };
    let mut out = Vec::new();
    for (k, p) in input.fixed.iter().chain(layout.positions.iter()) {
        let v = input.visuals.get(k).unwrap_or(&default_visual);
        out.push(SceneItem {
            key: k.clone(),
            pos: *p,
            group: *group_of.get(k.as_str()).unwrap_or(&-1),
            hue_bin: v.hue_bin,
            label_chars: v.label_chars,
            mini: v.mini.clone(),
        });
    }
    out
}

/// Runs the loop. `progress` receives short user-facing status lines.
pub fn run(input: &ReviewInput, start: LayoutParams, judge: &dyn Judge, progress: &mut dyn FnMut(&str)) -> ReviewOutcome {
    let mut attempts: Vec<Attempt> = Vec::new();
    let mut params = start;
    let planned: Vec<String> = input.pinned.iter().map(|i| i.key.clone()).chain(input.groups.iter().flat_map(|g| g.items.iter().map(|i| i.key.clone()))).collect();
    let fixed_pts: Vec<Point> = input.fixed.iter().map(|(_, p)| *p).collect();
    let origins: Vec<Point> = input.grid.monitors.iter().map(|m| m.origin).collect();
    let monitors: Vec<crate::types::Monitor> = input.grid.monitors.iter().map(|m| m.monitor.clone()).collect();
    let mut seen: HashSet<u64> = input.avoid_fingerprints.clone();

    for attempt in 0..MAX_ATTEMPTS {
        progress(&format!("Arranging candidate {} of {}...", attempt + 1, MAX_ATTEMPTS));
        let mut layout_res = layout::generate(&layout::LayoutInput { grid: input.grid, pinned: input.pinned, groups: input.groups, fixed: &fixed_pts }, &params);
        // Never present an arrangement the user already rejected, if any alternative exists.
        if let Ok(l) = &layout_res {
            let mut tries = 0;
            let mut fp = l.fingerprint();
            let mut p2 = params.clone();
            while seen.contains(&fp) && tries < 6 {
                p2 = layout::adjust(&p2, &[], None, attempt + tries + 3);
                match layout::generate(&layout::LayoutInput { grid: input.grid, pinned: input.pinned, groups: input.groups, fixed: &fixed_pts }, &p2) {
                    Ok(l2) => {
                        fp = l2.fingerprint();
                        if !seen.contains(&fp) {
                            params = p2.clone();
                            layout_res = Ok(l2);
                            break;
                        }
                    }
                    Err(_) => break,
                }
                tries += 1;
            }
        }
        match layout_res {
            Err(e) => {
                attempts.push(Attempt { params: params.clone(), layout: None, evaluation: None, fingerprint: 0, error: Some(e.to_string()) });
                params = layout::adjust(&params, &[layout::Suggestion::TightenGroups, layout::Suggestion::UseOtherMonitors], None, attempt);
                continue;
            }
            Ok(layout) => {
                progress("The Inspector is listening...");
                let items = build_scene_items(input, &layout);
                let scene = Scene {
                    monitors: &monitors,
                    origins: &origins,
                    cell_w: input.grid.cell.w,
                    cell_h: input.grid.cell.h,
                    icon_px: input.grid.icon_px,
                    wallpapers: input.wallpapers,
                    items: &items,
                    planned: &planned,
                };
                let eval = judge.evaluate(&scene);
                let fp = layout.fingerprint();
                seen.insert(fp);
                let approved = eval.approved;
                let next = if approved { None } else { Some(layout::adjust(&layout.params, &eval.suggestions, eval.avoid_hint, attempt)) };
                attempts.push(Attempt { params: layout.params.clone(), layout: Some(layout), evaluation: Some(eval), fingerprint: fp, error: None });
                if approved {
                    return ReviewOutcome { verdict: Verdict::Approved(attempts.len() - 1), attempts };
                }
                if attempt + 1 < MAX_ATTEMPTS {
                    progress(REJECT_LINE);
                }
                params = next.unwrap();
            }
        }
    }
    let best = attempts
        .iter()
        .enumerate()
        .filter(|(_, a)| a.evaluation.as_ref().map(|e| e.geometry_ok()).unwrap_or(false))
        .max_by(|a, b| a.1.evaluation.as_ref().unwrap().overall.partial_cmp(&b.1.evaluation.as_ref().unwrap().overall).unwrap())
        .map(|(i, _)| i);
    match best {
        Some(i) => {
            progress(FALLBACK_LINE);
            ReviewOutcome { attempts, verdict: Verdict::BestOfRejected(i) }
        }
        None => ReviewOutcome { attempts, verdict: Verdict::NoSafeCandidate },
    }
}
