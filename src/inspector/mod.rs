//! Model B: the Inspector. An excessively strict reviewer of proposed desktop
//! arrangements. It returns a structured verdict and never touches the filesystem.

pub mod analytic;
pub mod geometry;
pub mod model;

use crate::layout::{FracRect, Suggestion};
use crate::preview::{self, PreviewIcon, RenderSpec};
use crate::types::{Monitor, Point, RgbImage};
use analytic::{MonitorScene, ScoreItem, CRITERIA, NUM_CRITERIA};
use geometry::GeometryIssue;
use model::InspectorModel;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    Misaligned,
    CrampedSpacing,
    Unbalanced,
    GroupsRunTogether,
    Cluttered,
    ColorChaos,
    EmptySpaceFragmented,
    LabelsUnreadable,
    ObstructsWallpaper,
    BelowStandard,
    GeometryFailure,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScoreSource {
    Model,
    ModelBlended,
    /// No trained Inspector in this build: analytic rule-based scores only.
    AnalyticFallback,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Evaluation {
    pub overall: f32,
    /// Named criterion scores (all 10, including overall).
    pub criteria: Vec<(String, f32)>,
    pub approved: bool,
    pub reasons: Vec<Reason>,
    pub suggestions: Vec<Suggestion>,
    pub geometry: Vec<GeometryIssue>,
    pub avoid_hint: Option<FracRect>,
    pub source: ScoreSource,
    /// Analytic scores, kept for diagnostics even when the model decides.
    pub analytic: Vec<f32>,
}

impl Evaluation {
    pub fn geometry_ok(&self) -> bool {
        self.geometry.is_empty()
    }
    pub fn score(&self, name: &str) -> f32 {
        self.criteria.iter().find(|(n, _)| n == name).map(|(_, v)| *v).unwrap_or(0.0)
    }
}

/// Everything visible on the proposed desktop.
pub struct Scene<'a> {
    pub monitors: &'a [Monitor],
    /// Grid origin per monitor (same order as `monitors`).
    pub origins: &'a [Point],
    pub cell_w: i32,
    pub cell_h: i32,
    pub icon_px: i32,
    /// Wallpaper per monitor, any size (resized as needed).
    pub wallpapers: &'a [RgbImage],
    pub items: &'a [SceneItem],
    /// Keys that the plan requires to be on the desktop.
    pub planned: &'a [String],
}

pub struct SceneItem {
    pub key: String,
    pub pos: Point,
    pub group: i32,
    pub hue_bin: usize,
    pub label_chars: usize,
    pub mini: Vec<u8>,
}

/// Abstracts the judge so the review loop can be tested with scripted verdicts.
pub trait Judge {
    fn evaluate(&self, scene: &Scene) -> Evaluation;
}

pub struct Inspector {
    model: Option<InspectorModel>,
    pub approve_overall: f32,
    pub approve_min: f32,
}

impl Inspector {
    pub fn load_embedded() -> Inspector {
        let model = crate::embedded::INSPECTOR.and_then(|b| match InspectorModel::from_bytes(b) {
            Ok(m) => Some(m),
            Err(e) => {
                crate::diagnostics::log(&format!("inspector model unusable, using analytic fallback: {e}"));
                None
            }
        });
        Inspector::with_model(model)
    }

    pub fn with_model(model: Option<InspectorModel>) -> Inspector {
        let (o, m) = model.as_ref().map(|m| (m.approve_overall, m.approve_min)).unwrap_or((0.62, 0.30));
        Inspector { model, approve_overall: o, approve_min: m }
    }

    pub fn has_model(&self) -> bool {
        self.model.is_some()
    }

    pub fn model(&self) -> Option<&InspectorModel> {
        self.model.as_ref()
    }

    /// Renders and scores one monitor. Returns (scores, analytic scores, item count).
    fn score_monitor(&self, scene: &Scene, mi: usize) -> Option<MonitorScores> {
        let mon = &scene.monitors[mi];
        let items: Vec<&SceneItem> = scene.items.iter().filter(|i| mon.full.contains(i.pos)).collect();
        if items.is_empty() {
            return None;
        }
        let wp = &scene.wallpapers[mi.min(scene.wallpapers.len().saturating_sub(1))];
        let icons: Vec<PreviewIcon> = items.iter().map(|i| PreviewIcon { pos: i.pos, mini: &i.mini, label_chars: i.label_chars }).collect();
        let img = preview::render(&RenderSpec { monitor: mon, cell_w: scene.cell_w, cell_h: scene.cell_h, icon_px: scene.icon_px, wallpaper: wp, icons: &icons });
        let cm = preview::canvas_map(mon.full.width().max(1), mon.full.height().max(1));
        let small = wp.resized(cm.dw.max(1) as usize, cm.dh.max(1) as usize);
        let score_items: Vec<ScoreItem> = items.iter().map(|i| ScoreItem { pos: i.pos, group: i.group, hue_bin: i.hue_bin, label_chars: i.label_chars }).collect();
        let analytic = analytic::score(&MonitorScene {
            monitor: mon,
            origin: scene.origins[mi],
            cell_w: scene.cell_w,
            cell_h: scene.cell_h,
            icon_px: scene.icon_px,
            wallpaper: &small,
            items: &score_items,
        });
        let avoid = analytic::salient_region(mon, &small);
        let scores = match &self.model {
            Some(m) => match m.predict(&preview::to_tensor(&img)) {
                Ok(p) => {
                    let b = m.blend_analytic.clamp(0.0, 1.0);
                    let mut s = [0f32; NUM_CRITERIA];
                    for k in 0..NUM_CRITERIA {
                        s[k] = (1.0 - b) * p[k] + b * analytic[k];
                    }
                    s
                }
                Err(e) => {
                    crate::diagnostics::log(&format!("inspector inference failed: {e}"));
                    analytic
                }
            },
            None => analytic,
        };
        if crate::diagnostics::debug_enabled() {
            crate::diagnostics::save_preview(&img, mi);
        }
        Some((scores, analytic, items.len(), if mi == 0 { avoid } else { None }))
    }
}

/// (scores, analytic scores, item count, wallpaper avoid hint) for one monitor.
type MonitorScores = ([f32; NUM_CRITERIA], [f32; NUM_CRITERIA], usize, Option<FracRect>);

pub fn verdict(
    scores: [f32; NUM_CRITERIA],
    geometry: Vec<GeometryIssue>,
    approve_overall: f32,
    approve_min: f32,
    avoid_hint: Option<FracRect>,
    source: ScoreSource,
    analytic: Vec<f32>,
) -> Evaluation {
    let mut reasons = Vec::new();
    let mut suggestions = Vec::new();
    let table: [(usize, f32, Reason, &[Suggestion]); 9] = [
        (0, 0.5, Reason::Misaligned, &[Suggestion::SnapToGrid]),
        (1, 0.5, Reason::CrampedSpacing, &[Suggestion::WidenGroupGaps]),
        (2, 0.5, Reason::Unbalanced, &[Suggestion::ShortenColumns]),
        (3, 0.5, Reason::GroupsRunTogether, &[Suggestion::WidenGroupGaps]),
        (4, 0.5, Reason::Cluttered, &[Suggestion::MergeTinyGroups, Suggestion::UseOtherMonitors]),
        (5, 0.2, Reason::ColorChaos, &[Suggestion::SortByColor]),
        (6, 0.5, Reason::EmptySpaceFragmented, &[Suggestion::SwitchFlow]),
        (7, 0.5, Reason::LabelsUnreadable, &[Suggestion::MoveToCalmerArea]),
        (8, 0.5, Reason::ObstructsWallpaper, &[Suggestion::MoveAwayFromWallpaperSubject]),
    ];
    for (i, th, r, s) in table {
        if scores[i] < th {
            reasons.push(r);
            for x in s {
                if !suggestions.contains(x) {
                    suggestions.push(*x);
                }
            }
        }
    }
    let overall = scores[9];
    if overall < approve_overall {
        reasons.push(Reason::BelowStandard);
    }
    if !geometry.is_empty() {
        reasons.push(Reason::GeometryFailure);
        if !suggestions.contains(&Suggestion::WidenGroupGaps) {
            suggestions.push(Suggestion::TightenGroups);
        }
    }
    // colour consistency is advisory: never blocks approval on its own
    let min_ok = scores.iter().enumerate().filter(|(i, _)| *i != 5 && *i != 9).all(|(_, v)| *v >= approve_min);
    let approved = overall >= approve_overall && min_ok && geometry.is_empty();
    Evaluation {
        overall,
        criteria: CRITERIA.iter().zip(scores.iter()).map(|(n, v)| (n.to_string(), *v)).collect(),
        approved,
        reasons,
        suggestions,
        geometry,
        avoid_hint,
        source,
        analytic,
    }
}

impl Judge for Inspector {
    fn evaluate(&self, scene: &Scene) -> Evaluation {
        let geo_items: Vec<geometry::GeoItem> = scene.items.iter().map(|i| geometry::GeoItem { key: &i.key, pos: i.pos }).collect();
        let geometry = geometry::check(&geo_items, scene.planned, scene.monitors, scene.cell_w, scene.cell_h, scene.icon_px);
        let mut acc = [0f32; NUM_CRITERIA];
        let mut acc_a = [0f32; NUM_CRITERIA];
        let mut total = 0usize;
        let mut avoid = None;
        for mi in 0..scene.monitors.len() {
            if let Some((s, a, n, av)) = self.score_monitor(scene, mi) {
                for k in 0..NUM_CRITERIA {
                    acc[k] += s[k] * n as f32;
                    acc_a[k] += a[k] * n as f32;
                }
                total += n;
                if av.is_some() {
                    avoid = av;
                }
            }
        }
        if total > 0 {
            for k in 0..NUM_CRITERIA {
                acc[k] /= total as f32;
                acc_a[k] /= total as f32;
            }
        } else {
            acc = [1.0; NUM_CRITERIA];
            acc_a = [1.0; NUM_CRITERIA];
        }
        let source = match &self.model {
            Some(m) if m.blend_analytic > 0.0 => ScoreSource::ModelBlended,
            Some(_) => ScoreSource::Model,
            None => ScoreSource::AnalyticFallback,
        };
        verdict(acc, geometry, self.approve_overall, self.approve_min, avoid, source, acc_a.to_vec())
    }
}
