//! Review-loop and classification tests.

mod common;

use common::*;
use fomd::engine::{AutoArrangeChoice, Outcome, Request};
use fomd::layout::{Grid, Group, LayoutItem, LayoutParams};
use fomd::organizer::features::ItemRecord;
use fomd::organizer::{ClassSource, Organizer};
use fomd::review::{self, ReviewInput, Verdict};
use fomd::types::{Category, Grouping, Mode, RgbImage};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

fn groups(n: usize) -> Vec<Group> {
    (0..n)
        .map(|g| Group {
            key: format!("g{g}"),
            title: format!("G{g}"),
            items: (0..4).map(|i| LayoutItem { key: format!("g{g}i{i}"), name: format!("item {g} {i}"), hue_bin: g % 9, usage: 0.0 }).collect(),
            priority: g as i32,
        })
        .collect()
}

fn run_with(scores: Vec<f32>) -> (review::ReviewOutcome, usize, Vec<String>) {
    let grid = Grid::from_view(&view_info(), &[]);
    let gs = groups(3);
    let visuals = HashMap::new();
    let wps = vec![RgbImage::new(160, 90, [20, 40, 80])];
    let shown = HashSet::new();
    let input = ReviewInput { grid: &grid, pinned: &[], groups: &gs, fixed: &[], visuals: &visuals, wallpapers: &wps, avoid_fingerprints: &shown };
    let calls = Arc::new(AtomicUsize::new(0));
    let judge = ScriptedJudge { scores, calls: calls.clone() };
    let mut msgs = Vec::new();
    let out = review::run(&input, LayoutParams::default(), &judge, &mut |m| msgs.push(m.to_string()));
    (out, calls.load(Ordering::SeqCst), msgs)
}

#[test]
fn approved_first_try() {
    let (out, calls, msgs) = run_with(vec![0.9]);
    assert_eq!(out.verdict, Verdict::Approved(0));
    assert_eq!(calls, 1);
    assert!(!msgs.iter().any(|m| m == review::REJECT_LINE));
}

#[test]
fn rejection_then_retry_changes_layout() {
    let (out, calls, msgs) = run_with(vec![0.3, 0.9]);
    assert_eq!(out.verdict, Verdict::Approved(1));
    assert_eq!(calls, 2);
    assert!(msgs.iter().any(|m| m == review::REJECT_LINE));
    let a = &out.attempts[0];
    let b = &out.attempts[1];
    assert_ne!(a.params, b.params, "retry must change parameters based on feedback");
    assert_ne!(a.fingerprint, b.fingerprint, "retry must change the arrangement");
    // the scripted judge flags spacing; the engine should have widened gaps
    assert!(b.params.group_gap > a.params.group_gap);
}

#[test]
fn all_three_fail_picks_best_safe_candidate() {
    let (out, calls, msgs) = run_with(vec![0.3, 0.5, 0.4]);
    assert_eq!(calls, 3);
    assert_eq!(out.verdict, Verdict::BestOfRejected(1));
    assert!(msgs.iter().any(|m| m == review::FALLBACK_LINE));
    let fps: HashSet<u64> = out.attempts.iter().map(|a| a.fingerprint).collect();
    assert_eq!(fps.len(), 3, "each attempt must be a different arrangement");
}

#[test]
fn no_safe_candidate_cancels_without_touching_anything() {
    let f = Fixture::new("nosafe");
    // more items than the screen has cells → no layout can be produced
    f.view.state.lock().unwrap().info.monitors[0].work = fomd::types::Rect::new(0, 0, 150, 200);
    f.view.state.lock().unwrap().info.monitors[0].full = fomd::types::Rect::new(0, 0, 150, 240);
    for i in 0..10 {
        f.file(&format!("App {i}.lnk"), "x");
    }
    let before = f.tree();
    let mut e = f.engine();
    let out = e.organize(Request { mode: Mode::Shortcuts, grouping: Grouping::Purpose, auto_arrange: AutoArrangeChoice::Ask }, &mut |_| {}).unwrap();
    assert!(matches!(out, Outcome::Cancelled(_)), "{out:?}");
    assert_eq!(f.tree(), before);
    assert!(fomd::txn::JournalStore::new(&f.appdata).unwrap().load_active().unwrap().is_none());
}

#[test]
fn do_it_again_avoids_identical_arrangement() {
    let f = Fixture::new("again");
    for n in ["Steam", "Discord", "Google Chrome", "Visual Studio Code", "Spotify", "Blender", "Notion", "7-Zip"] {
        f.file(&format!("{n}.lnk"), "x");
    }
    let mut e = f.engine();
    e.set_judge(Box::new(ScriptedJudge { scores: vec![0.9], calls: Arc::new(AtomicUsize::new(0)) }));
    let r = Request { mode: Mode::Shortcuts, grouping: Grouping::Purpose, auto_arrange: AutoArrangeChoice::Ask };
    e.organize(r, &mut |_| {}).unwrap();
    let first = f.positions();
    e.retry(&mut |_| {}).unwrap();
    let second = f.positions();
    assert_ne!(first, second, "\"Do it again\" must produce a different arrangement");
    e.cancel().unwrap();
}

fn rec(kind: &str, name: &str) -> ItemRecord {
    ItemRecord { kind: kind.into(), name: name.into(), extension: fomd::util::extension_lower(name), ..Default::default() }
}

#[test]
fn rule_fallback_is_labelled_and_conservative() {
    let o = Organizer::with_model(None);
    let c = o.classify_record(&rec("shortcut", "Discord"));
    assert_eq!(c.category, Category::Communication);
    assert_eq!(c.source, ClassSource::RulesNoModel);
    let u = o.classify_record(&rec("shortcut", "Qwzx Flarbtool 3000"));
    assert_eq!(u.category, Category::MiscApp, "unknown apps fall back to misc");
    assert!(u.conservative);
    let f = o.classify_record(&rec("file", "mystery.blob"));
    assert_eq!(f.category, Category::MiscFile);
    assert!(f.conservative, "unknown files are not filed away");
}

#[test]
fn embedded_model_classifies_common_apps() {
    let o = Organizer::load_embedded();
    if !o.has_model() {
        eprintln!("organizer model not trained in this build; skipping");
        return;
    }
    let cases = [
        ("shortcut", "Steam", Category::Games),
        ("shortcut", "Visual Studio Code", Category::Development),
        ("shortcut", "Discord", Category::Communication),
        ("shortcut", "Google Chrome", Category::Browsers),
        ("shortcut", "Spotify", Category::Media),
        ("shortcut", "Blender 4.2", Category::Creative),
        ("file", "Calc HW 7.pdf", Category::School),
        ("file", "IMG_2041.jpg", Category::Images),
        ("file", "node-v22.1.0-x64.msi", Category::Installers),
        ("file", "backup.zip", Category::Archives),
    ];
    let mut wrong = Vec::new();
    for (k, n, want) in cases {
        let c = o.classify_record(&rec(k, n));
        if c.category != want {
            wrong.push(format!("{n}: got {:?} ({:.2}) want {want:?}", c.category, c.confidence));
        }
    }
    assert!(wrong.len() <= 1, "{wrong:?}");
}

#[test]
fn unknown_application_gets_a_valid_low_confidence_result() {
    let o = Organizer::load_embedded();
    let c = o.classify_record(&rec("shortcut", "Zorblax Quantum Defrobulator"));
    assert!(c.category.is_app());
    assert!(c.confidence <= 1.0);
    let d = o.classify_record(&rec("file", "zzqx.qqq"));
    assert!(!d.category.is_app());
}

#[test]
fn model_files_parse_and_match_contract() {
    if let Some(b) = fomd::embedded::ORGANIZER {
        let m = fomd::organizer::model::OrganizerModel::from_bytes(b).unwrap();
        assert!(m.file_bytes < 1_100_000, "organizer model is {} bytes", m.file_bytes);
    }
    if let Some(b) = fomd::embedded::INSPECTOR {
        let m = fomd::inspector::model::InspectorModel::from_bytes(b).unwrap();
        assert!(m.file_bytes < 1_100_000, "inspector model is {} bytes", m.file_bytes);
        let x = vec![0.5f32; 3 * 100 * 160];
        let y = m.predict(&x).unwrap();
        assert!(y.iter().all(|v| (0.0..=1.0).contains(v)));
    }
}

#[test]
fn shared_feature_vectors_match_python() {
    // Generated by training/common/make_feature_vectors.py from the Python implementation.
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("training/common/feature_vectors.json");
    let Ok(text) = std::fs::read_to_string(&p) else {
        eprintln!("feature_vectors.json missing; skipping");
        return;
    };
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    for case in v.as_array().unwrap() {
        let r: ItemRecord = serde_json::from_value(case["record"].clone()).unwrap();
        let want: Vec<String> = serde_json::from_value(case["features"].clone()).unwrap();
        assert_eq!(fomd::organizer::features::feature_strings(&r), want, "record {:?}", r.name);
        let dense: Vec<f32> = serde_json::from_value(case["dense"].clone()).unwrap();
        let got = fomd::organizer::features::dense_features(&r);
        for (a, b) in got.iter().zip(&dense) {
            assert!((a - b).abs() < 1e-5, "dense mismatch for {}", r.name);
        }
    }
}

#[test]
fn shared_render_matches_python() {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("training/common/render_vectors.json");
    let Ok(text) = std::fs::read_to_string(&p) else {
        eprintln!("render_vectors.json missing; skipping");
        return;
    };
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    for case in v.as_array().unwrap() {
        let mon: fomd::types::Monitor = serde_json::from_value(case["monitor"].clone()).unwrap();
        let wp = RgbImage { w: case["wp_w"].as_u64().unwrap() as usize, h: case["wp_h"].as_u64().unwrap() as usize, data: serde_json::from_value(case["wp"].clone()).unwrap() };
        let icons_v: Vec<(i32, i32, usize, Vec<u8>)> = serde_json::from_value(case["icons"].clone()).unwrap();
        let icons: Vec<fomd::preview::PreviewIcon> = icons_v.iter().map(|(x, y, l, m)| fomd::preview::PreviewIcon { pos: fomd::types::Point::new(*x, *y), mini: m, label_chars: *l }).collect();
        let img = fomd::preview::render(&fomd::preview::RenderSpec {
            monitor: &mon,
            cell_w: case["cell_w"].as_i64().unwrap() as i32,
            cell_h: case["cell_h"].as_i64().unwrap() as i32,
            icon_px: case["icon_px"].as_i64().unwrap() as i32,
            wallpaper: &wp,
            icons: &icons,
        });
        let want: Vec<u8> = serde_json::from_value(case["canvas"].clone()).unwrap();
        let diff = img.data.iter().zip(&want).filter(|(a, b)| (**a as i32 - **b as i32).abs() > 1).count();
        assert_eq!(diff, 0, "render mismatch in {diff} channels");
    }
}

#[test]
fn organizer_rust_inference_matches_python_export() {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("training/organizer/parity.json");
    let (Ok(text), Some(bytes)) = (std::fs::read_to_string(&p), fomd::embedded::ORGANIZER) else {
        eprintln!("parity.json or model missing; skipping");
        return;
    };
    let m = fomd::organizer::model::OrganizerModel::from_bytes(bytes).unwrap();
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    for case in v.as_array().unwrap() {
        let r: ItemRecord = serde_json::from_value(case["record"].clone()).unwrap();
        let want: Vec<f32> = serde_json::from_value(case["category_probs"].clone()).unwrap();
        let got = m.predict(&r);
        for (a, b) in got.category_probs.iter().zip(&want) {
            assert!((a - b).abs() < 2e-3, "{}: {a} vs {b}", r.name);
        }
    }
}

#[test]
fn inspector_rust_inference_matches_python_export() {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("training/inspector/parity.json");
    let (Ok(text), Some(bytes)) = (std::fs::read_to_string(&p), fomd::embedded::INSPECTOR) else {
        eprintln!("inspector parity.json or model missing; skipping");
        return;
    };
    let m = fomd::inspector::model::InspectorModel::from_bytes(bytes).unwrap();
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    for case in v.as_array().unwrap() {
        let canvas: Vec<u8> = serde_json::from_value(case["canvas"].clone()).unwrap();
        let want: Vec<f32> = serde_json::from_value(case["scores"].clone()).unwrap();
        let img = RgbImage { w: 160, h: 100, data: canvas };
        let got = m.predict(&fomd::preview::to_tensor(&img)).unwrap();
        for (a, b) in got.iter().zip(&want) {
            assert!((a - b).abs() < 2e-3, "{a} vs {b}");
        }
    }
}
