//! Read-only command-line switches for diagnostics and benchmarks.

use crate::inspector::model::InspectorModel;
use crate::inspector::{Inspector, Judge, Scene, SceneItem};
use crate::organizer::features::ItemRecord;
use crate::organizer::model::OrganizerModel;
use crate::organizer::Organizer;
use crate::types::{Monitor, Point, Rect, RgbImage};
use std::io::Write;
use std::time::Instant;
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::GetCurrentProcess;

fn out(s: &str) {
    let _ = writeln!(std::io::stdout(), "{s}");
}

pub fn mem_mb() -> (f64, f64) {
    unsafe {
        let mut c = PROCESS_MEMORY_COUNTERS { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
        if GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb).is_ok() {
            (c.WorkingSetSize as f64 / 1048576.0, c.PeakWorkingSetSize as f64 / 1048576.0)
        } else {
            (0.0, 0.0)
        }
    }
}

pub fn run(args: &[String]) -> i32 {
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
    match args[0].as_str() {
        "--version" => {
            out(&format!("FatherOrganizeMyDesktop {}", env!("CARGO_PKG_VERSION")));
            out(&format!("organizer model: {}", if crate::embedded::ORGANIZER.is_some() { "embedded" } else { "NOT TRAINED (rule-based fallback)" }));
            out(&format!("inspector model: {}", if crate::embedded::INSPECTOR.is_some() { "embedded" } else { "NOT TRAINED (analytic fallback)" }));
            0
        }
        "--bench" => bench(),
        "--scan" => scan(),
        "--preview" => preview(args.get(1).map(String::as_str)),
        "--recover" => match super::build_engine().and_then(|mut e| e.recover()) {
            Ok(Some(m)) => {
                out(&m);
                0
            }
            Ok(None) => {
                out("No interrupted transaction found.");
                0
            }
            Err(e) => {
                out(&format!("Recovery failed: {e}"));
                1
            }
        },
        other => {
            out(&format!("Unknown option {other}. Options: --scan --bench --recover --version"));
            2
        }
    }
}

/// Plans and self-reviews an arrangement of the real desktop and prints it as JSON
/// (or writes it to a file). Reads only: no file is moved and no icon is positioned.
fn preview(path: Option<&str>) -> i32 {
    use crate::engine::{AutoArrangeChoice, Request};
    let mut engine = match super::build_engine() {
        Ok(e) => e,
        Err(e) => {
            out(&format!("error: {e}"));
            return 1;
        }
    };
    engine.begin_session(Request { mode: crate::types::Mode::Shortcuts, grouping: crate::types::Grouping::Automatic, auto_arrange: AutoArrangeChoice::TurnOffTemporarily });
    let mut log = Vec::new();
    let prepared = match engine.prepare(&mut |s: &str| log.push(s.to_string())) {
        Ok(Ok(p)) => p,
        Ok(Err(o)) => {
            out(&format!("nothing to preview: {o:?}"));
            return 0;
        }
        Err(e) => {
            out(&format!("error: {e}"));
            return 1;
        }
    };
    let name_of = |k: &str| prepared.snap.items.iter().find(|i| i.parsing_name == k).map(|i| i.display_name.clone()).unwrap_or_else(|| k.to_string());
    let mut items = Vec::new();
    if let Some(l) = &prepared.chosen_layout {
        for (gi, (g, keys)) in l.groups.iter().enumerate() {
            for k in keys {
                let p = l.positions.iter().find(|x| &x.0 == k).map(|x| x.1).unwrap_or_default();
                items.push(serde_json::json!({"name": name_of(k), "group": g, "group_index": gi, "x": p.x, "y": p.y}));
            }
        }
    }
    for (k, p) in &prepared.plan.fixed {
        items.push(serde_json::json!({"name": name_of(k), "group": "fixed", "group_index": -1, "x": p.x, "y": p.y}));
    }
    let attempts: Vec<_> = prepared
        .outcome
        .as_ref()
        .map(|o| o.attempts.iter().map(|a| serde_json::json!({"params": a.params, "evaluation": a.evaluation, "error": a.error})).collect())
        .unwrap_or_default();
    let doc = serde_json::json!({
        "monitors": prepared.info.monitors,
        "cell": {"w": prepared.grid.cell.w, "h": prepared.grid.cell.h},
        "icon_px": prepared.info.icon_px,
        "verdict": prepared.outcome.as_ref().map(|o| format!("{:?}", o.verdict)),
        "progress": log,
        "attempts": attempts,
        "items": items,
    });
    let text = serde_json::to_string_pretty(&doc).unwrap_or_default();
    match path {
        Some(p) => {
            if let Err(e) = std::fs::write(p, text) {
                out(&format!("error: {e}"));
                return 1;
            }
            out(&format!("wrote {p}"));
        }
        None => out(&text),
    }
    0
}

/// Scans and classifies the real desktop. Reads only; changes nothing.
fn scan() -> i32 {
    let t0 = Instant::now();
    let engine = match super::build_engine() {
        Ok(e) => e,
        Err(e) => {
            out(&format!("error: {e}"));
            return 1;
        }
    };
    let mut view = match engine.views.open() {
        Ok(v) => v,
        Err(e) => {
            out(&format!("error: {e}"));
            return 1;
        }
    };
    let snap = match crate::scanner::scan(view.as_mut(), &engine.paths, engine.meta.as_ref(), &mut |_| {}) {
        Ok(s) => s,
        Err(e) => {
            out(&format!("error: {e}"));
            return 1;
        }
    };
    let t_scan = t0.elapsed();
    let t1 = Instant::now();
    let org = Organizer::load_embedded();
    let classes: Vec<_> = snap.items.iter().map(|i| org.classify(i)).collect();
    let t_class = t1.elapsed();
    let mut report = String::new();
    report.push_str(&format!("desktop: {}\npublic: {:?}\n", engine.paths.user.display(), engine.paths.public));
    report.push_str(&format!(
        "view: spacing {}x{}, icon {}px, auto-arrange {}, snap {}, hidden {}\n",
        snap.info.spacing.w, snap.info.spacing.h, snap.info.icon_px, snap.info.auto_arrange, snap.info.snap_to_grid, snap.info.icons_hidden
    ));
    for m in &snap.info.monitors {
        report.push_str(&format!("monitor: {:?} work {:?} primary {} dpi {}\n", m.full, m.work, m.primary, m.dpi));
    }
    report.push_str(&format!("organizer: {}\n\n", if org.has_model() { "model" } else { "rule-based fallback" }));
    for (it, c) in snap.items.iter().zip(&classes) {
        report.push_str(&format!(
            "{:<40} {:<10} {:<8} -> {:<13} {:>5.2} {:?}{}{}{}\n",
            it.display_name.chars().take(40).collect::<String>(),
            it.kind.as_str(),
            format!("{:?}", it.origin),
            c.category.as_str(),
            c.confidence,
            c.source,
            if it.meta.broken { " BROKEN" } else { "" },
            if it.meta.usage.is_some() { " usage" } else { "" },
            c.evidence.as_ref().map(|e| format!(" ({e})")).unwrap_or_default()
        ));
    }
    let (ws, peak) = mem_mb();
    report.push_str(&format!("\nscan {:.1} ms for {} items, classify {:.2} ms, working set {:.1} MB (peak {:.1} MB)\n", t_scan.as_secs_f64() * 1000.0, snap.items.len(), t_class.as_secs_f64() * 1000.0, ws, peak));
    out(&report);
    if let Some(d) = crate::diagnostics::dir() {
        let _ = std::fs::write(d.join("scan-report.txt"), &report);
    }
    0
}

fn bench() -> i32 {
    let (ws0, _) = mem_mb();
    out(&format!("baseline working set: {ws0:.1} MB"));
    // Organizer
    match crate::embedded::ORGANIZER {
        Some(b) => {
            let t = Instant::now();
            let m = OrganizerModel::from_bytes(b).expect("organizer model");
            let load = t.elapsed();
            let recs: Vec<ItemRecord> = (0..2000)
                .map(|i| ItemRecord {
                    kind: if i % 3 == 0 { "file".into() } else { "shortcut".into() },
                    name: format!("Some Application {i} - Shortcut"),
                    target: Some(format!("C:\\Program Files\\Vendor{i}\\app{i}.exe")),
                    exe: Some(format!("app{i}.exe")),
                    extension: if i % 3 == 0 { Some("pdf".into()) } else { None },
                    ..Default::default()
                })
                .collect();
            let t = Instant::now();
            let mut s = 0f32;
            for r in &recs {
                s += m.predict(r).category_probs[0];
            }
            let per = t.elapsed().as_secs_f64() * 1e6 / recs.len() as f64;
            out(&format!("organizer: file {} bytes, load {:.2} ms, inference {:.1} us/item (checksum {s:.3})", m.file_bytes, load.as_secs_f64() * 1000.0, per));
        }
        None => out("organizer: NOT TRAINED (rule-based fallback in use)"),
    }
    let (ws1, _) = mem_mb();
    // Inspector
    match crate::embedded::INSPECTOR {
        Some(b) => {
            let t = Instant::now();
            let m = InspectorModel::from_bytes(b).expect("inspector model");
            let load = t.elapsed();
            let file_bytes = m.file_bytes;
            let insp = Inspector::with_model(Some(m));
            let mon = vec![Monitor { full: Rect::new(0, 0, 1920, 1080), work: Rect::new(0, 0, 1920, 1040), primary: true, dpi: 96 }];
            let wp = vec![RgbImage::new(160, 90, [40, 90, 160])];
            let items: Vec<SceneItem> = (0..60)
                .map(|i| SceneItem { key: format!("k{i}"), pos: Point::new((i / 10) * 75, 2 + (i % 10) * 100), group: i / 10, hue_bin: (i % 9) as usize, label_chars: 9, mini: vec![200; 256] })
                .collect();
            let scene = Scene { monitors: &mon, origins: &[Point::new(0, 2)], cell_w: 75, cell_h: 100, icon_px: 48, wallpapers: &wp, items: &items, planned: &[] };
            let n = 50;
            let t = Instant::now();
            let mut o = 0.0;
            for _ in 0..n {
                o += insp.evaluate(&scene).overall;
            }
            let per = t.elapsed().as_secs_f64() * 1000.0 / n as f64;
            out(&format!("inspector: file {} bytes, load {:.2} ms, full evaluation (render+CNN+analytic+geometry, 60 icons) {:.2} ms (mean overall {:.2})", file_bytes, load.as_secs_f64() * 1000.0, per, o / n as f32));
        }
        None => out("inspector: NOT TRAINED (analytic fallback in use)"),
    }
    let (ws2, peak) = mem_mb();
    out(&format!("working set: {ws0:.1} MB -> {ws1:.1} MB (organizer) -> {ws2:.1} MB (inspector), peak {peak:.1} MB"));
    0
}
