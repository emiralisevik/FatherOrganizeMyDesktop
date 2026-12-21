//! Transaction, rollback, recovery and undo tests. All in temp directories.

mod common;

use common::*;
use fomd::engine::{AutoArrangeChoice, Outcome, Request};
use fomd::txn::journal::{JournalStore, OpStatus, TxnState};
use fomd::txn::recovery::{recover, Recovery};
use fomd::txn::{RealFs, Transaction};
use fomd::types::{Grouping, Mode, Point};
use std::collections::HashMap;
use std::sync::Arc;

fn req(mode: Mode) -> Request {
    Request { mode, grouping: Grouping::Purpose, auto_arrange: AutoArrangeChoice::Ask }
}

fn sample_desktop(f: &Fixture) {
    f.file("Calc HW 7.pdf", "a");
    f.file("vacation.jpg", "b");
    f.file("Screenshot 2026-01-02.png", "c");
    f.file("song.mp3", "d");
    f.file("backup.zip", "e");
    f.file("ChromeSetup.exe", "f");
    f.file("notes.txt", "g");
    f.dir("my-rust-app", &[".git/", "Cargo.toml", "src/"]);
    f.dir("Taxes 2025", &["return.pdf"]);
    f.file("Discord.lnk", "lnk");
}

#[test]
fn folders_mode_preview_then_cancel_restores_exactly() {
    let f = Fixture::new("cancel");
    sample_desktop(&f);
    let mut e = f.engine();
    let before_tree = f.tree();
    // let the mock view assign initial positions
    let _ = fomd::shell::ViewFactory::open(&fomd::shell::MockFactory(f.view.clone())).unwrap().items();
    let before_pos = f.positions();

    let out = e.organize(req(Mode::Folders), &mut |_| {}).unwrap();
    assert!(matches!(out, Outcome::Preview(_)), "{out:?}");
    assert_ne!(f.tree(), before_tree, "preview should have moved files");
    assert!(!f.desktop.join("my-rust-app").exists(), "project folder moved into Code Projects");
    assert!(f.desktop.join("Taxes 2025").exists(), "user folders are preserved");

    e.cancel().unwrap();
    assert_eq!(f.tree(), before_tree, "cancel must restore every path");
    let after = f.positions();
    for (k, p) in before_pos {
        assert_eq!(after.get(&k), Some(&p), "icon {k} not restored");
    }
    assert!(JournalStore::new(&f.appdata).unwrap().load_active().unwrap().is_none());
}

#[test]
fn accept_then_undo() {
    let f = Fixture::new("undo");
    sample_desktop(&f);
    let mut e = f.engine();
    let before = f.tree();
    e.organize(req(Mode::Folders), &mut |_| {}).unwrap();
    e.accept().unwrap();
    let organized = f.tree();
    assert_ne!(organized, before);
    assert!(e.can_undo());
    let rep = e.undo_last().unwrap().expect("undo available");
    assert!(rep.conflicts.is_empty(), "{:?}", rep.conflicts);
    assert_eq!(f.tree(), before);
    assert!(!e.can_undo(), "undone transactions cannot be undone twice");
}

#[test]
fn naming_conflicts_never_overwrite() {
    let f = Fixture::new("conflict");
    // an existing user "Pictures" folder with a same-named file inside
    f.dir("Pictures", &[]);
    std::fs::write(f.desktop.join("Pictures").join("cat.jpg"), "ORIGINAL").unwrap();
    f.file("cat.jpg", "NEW");
    f.file("dog.jpg", "dog");
    let mut e = f.engine();
    e.organize(req(Mode::Folders), &mut |_| {}).unwrap();
    assert_eq!(std::fs::read_to_string(f.desktop.join("Pictures/cat.jpg")).unwrap(), "ORIGINAL");
    assert_eq!(std::fs::read_to_string(f.desktop.join("Pictures/cat (2).jpg")).unwrap(), "NEW");
    e.cancel().unwrap();
    assert_eq!(std::fs::read_to_string(f.desktop.join("cat.jpg")).unwrap(), "NEW");
    assert!(f.desktop.join("Pictures").exists(), "pre-existing folder must never be removed");
}

#[test]
fn locked_file_is_skipped_not_fatal() {
    let f = Fixture::new("locked");
    f.file("a.pdf", "a");
    f.file("b.pdf", "b");
    // 2nd mutating call (first file move after mkdir) fails with ERROR_SHARING_VIOLATION
    let fs = Arc::new(FaultyFs::new(2, 32));
    let mut e = f.engine_with(fs, HashMap::new());
    let out = e.organize(req(Mode::Folders), &mut |_| {}).unwrap();
    let Outcome::Preview(s) = out else { panic!("expected preview") };
    assert!(s.warnings.iter().any(|w| w.contains("skipped")), "{:?}", s.warnings);
    e.cancel().unwrap();
    assert!(f.desktop.join("a.pdf").exists() && f.desktop.join("b.pdf").exists());
}

#[test]
fn unexpected_failure_stops_and_rolls_back() {
    let f = Fixture::new("failure");
    for i in 0..5 {
        f.file(&format!("doc{i}.pdf"), "x");
    }
    let before = f.tree();
    // 4th call fails with ERROR_DISK_FULL (112): not skippable
    let fs = Arc::new(FaultyFs::new(4, 112));
    let mut e = f.engine_with(fs, HashMap::new());
    let err = e.organize(req(Mode::Folders), &mut |_| {}).unwrap_err();
    assert!(err.msg.contains("stopped safely"), "{}", err.msg);
    assert_eq!(f.tree(), before, "partial work must be rolled back");
    let store = JournalStore::new(&f.appdata).unwrap();
    assert!(store.load_active().unwrap().is_none());
    let h = store.history();
    assert_eq!(h[0].state, TxnState::RolledBack);
}

#[test]
fn interrupted_transaction_recovers_on_next_launch() {
    let f = Fixture::new("crash");
    let a = f.file("a.pdf", "a");
    let b = f.file("b.png", "b");
    let before = f.tree();
    let store = JournalStore::new(&f.appdata).unwrap();
    {
        let fs = RealFs;
        let mut t = Transaction::begin(&store, &fs, Mode::Folders, f.desktop.clone(), vec![]).unwrap();
        let d = f.desktop.join("Documents");
        t.plan_create_dir(d.clone());
        t.plan_move(a.clone(), d.join("a.pdf"));
        t.plan_move(b.clone(), d.join("b.png"));
        t.validate().unwrap();
        t.apply(&mut |_| {}).unwrap();
        // simulate a crash: the process dies here without commit or rollback
        std::mem::forget(t);
    }
    assert_ne!(f.tree(), before);
    match recover(&store, &RealFs).unwrap() {
        Recovery::RolledBack { report, .. } => assert_eq!(report.restored, 2),
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(f.tree(), before);
    assert!(matches!(recover(&store, &RealFs).unwrap(), Recovery::Nothing));
}

#[test]
fn crash_mid_operation_with_pending_op() {
    // Journal says op is Pending but the move actually happened (power cut between
    // the rename and the journal write). Recovery must still put it back.
    let f = Fixture::new("pending");
    let a = f.file("a.pdf", "a");
    let store = JournalStore::new(&f.appdata).unwrap();
    let fs = RealFs;
    let mut t = Transaction::begin(&store, &fs, Mode::Folders, f.desktop.clone(), vec![]).unwrap();
    let d = f.desktop.join("Docs");
    t.plan_create_dir(d.clone());
    t.plan_move(a.clone(), d.join("a.pdf"));
    t.validate().unwrap();
    std::fs::create_dir(&d).unwrap();
    std::fs::rename(&a, d.join("a.pdf")).unwrap();
    // journal still has both ops Pending, state Preparing
    drop(t);
    let r = recover(&store, &RealFs).unwrap();
    assert!(matches!(r, Recovery::RolledBack { .. }));
    assert!(a.exists());
    assert!(!d.exists());
}

#[test]
fn external_change_during_preview_preserves_both_versions() {
    let f = Fixture::new("external");
    f.file("report.pdf", "MINE");
    let mut e = f.engine();
    e.organize(req(Mode::Folders), &mut |_| {}).unwrap();
    // While previewing, another program writes a new report.pdf at the original path.
    std::fs::write(f.desktop.join("report.pdf"), "THEIRS").unwrap();
    let rep = e.cancel().unwrap();
    assert_eq!(rep.conflicts.len(), 1);
    assert_eq!(std::fs::read_to_string(f.desktop.join("report.pdf")).unwrap(), "THEIRS");
    assert_eq!(std::fs::read_to_string(f.desktop.join("report (FOMD restored).pdf")).unwrap(), "MINE");
}

#[test]
fn unicode_paths_round_trip() {
    let f = Fixture::new("unicode");
    f.file("Ünïcødé résumé 履歴書.pdf", "u");
    f.file("фото отпуск 🌴.jpg", "p");
    f.file("مستند.docx", "d");
    let before = f.tree();
    let mut e = f.engine();
    e.organize(req(Mode::Folders), &mut |_| {}).unwrap();
    assert!(f.tree().iter().any(|p| p.ends_with("фото отпуск 🌴.jpg") && p.contains('/')));
    e.cancel().unwrap();
    assert_eq!(f.tree(), before);
}

#[test]
fn empty_desktop_is_a_no_op() {
    let f = Fixture::new("empty");
    let mut e = f.engine();
    for m in [Mode::Shortcuts, Mode::Folders, Mode::Feao] {
        let out = e.organize(req(m), &mut |_| {}).unwrap();
        assert!(matches!(out, Outcome::NothingToDo(_)), "{m:?}: {out:?}");
    }
    assert!(f.tree().is_empty());
}

#[test]
fn feao_stages_broken_and_duplicate_shortcuts_and_recycles_on_accept() {
    let f = Fixture::new("feao");
    let broken = f.file("Old Game.lnk", "x");
    let d1 = f.file("Discord.lnk", "x");
    let d2 = f.file("Discord (2).lnk", "x");
    f.file("Steam.lnk", "x");
    f.file("essay.docx", "x");
    let mut sc = HashMap::new();
    sc.insert(broken.to_string_lossy().to_string(), ("C:\\Games\\Old\\old.exe".to_string(), true));
    sc.insert(d1.to_string_lossy().to_string(), ("C:\\Apps\\Discord\\Update.exe".to_string(), false));
    sc.insert(d2.to_string_lossy().to_string(), ("C:\\Apps\\Discord\\Update.exe".to_string(), false));
    let mut e = f.engine_with(safe_fs(), sc);
    let out = e.organize(req(Mode::Feao), &mut |_| {}).unwrap();
    let Outcome::Preview(s) = out else { panic!() };
    assert!(s.lines.iter().any(|l| l.contains("broken")), "{:?}", s.lines);
    assert!(!broken.exists(), "broken shortcut staged");
    assert!(!d2.exists(), "duplicate staged");
    assert!(d1.exists(), "original kept");
    e.accept().unwrap();
    // staged items went to the (test) recycle bin, never deleted
    let store = JournalStore::new(&f.appdata).unwrap();
    let j = store.last_committed().unwrap();
    let recycled = j.ops.iter().filter(|o| o.status == OpStatus::Recycled).count();
    assert_eq!(recycled, 2);
    let bin = f.appdata.join("staging").join("_test_recycle_bin");
    assert_eq!(std::fs::read_dir(bin).unwrap().count(), 2);
}

#[test]
fn feao_cancel_restores_staged_items() {
    let f = Fixture::new("feao-cancel");
    let broken = f.file("Old Game.lnk", "x");
    f.file("Steam.lnk", "x");
    let mut sc = HashMap::new();
    sc.insert(broken.to_string_lossy().to_string(), ("C:\\Games\\Old\\old.exe".to_string(), true));
    let before = f.tree();
    let mut e = f.engine_with(safe_fs(), sc);
    e.organize(req(Mode::Feao), &mut |_| {}).unwrap();
    assert!(!broken.exists());
    e.cancel().unwrap();
    assert_eq!(f.tree(), before);
}

#[test]
fn recycle_unavailable_keeps_items_in_staging() {
    let f = Fixture::new("norecycle");
    let broken = f.file("Old.lnk", "x");
    f.file("Steam.lnk", "x");
    let mut sc = HashMap::new();
    sc.insert(broken.to_string_lossy().to_string(), ("C:\\nope\\old.exe".to_string(), true));
    let mut fs = FaultyFs::new(usize::MAX, 0);
    fs.fail_recycle = true;
    let mut e = f.engine_with(Arc::new(fs), sc);
    e.organize(req(Mode::Feao), &mut |_| {}).unwrap();
    let msg = e.accept().unwrap();
    assert!(msg.contains("kept in"), "{msg}");
    let staged: Vec<_> = walk(&f.appdata.join("staging"));
    assert!(staged.iter().any(|p| p.ends_with("Old.lnk")), "item must survive: {staged:?}");
}

fn walk(p: &std::path::Path) -> Vec<String> {
    let mut v = Vec::new();
    if let Ok(rd) = std::fs::read_dir(p) {
        for e in rd.flatten() {
            v.push(e.path().to_string_lossy().to_string());
            if e.path().is_dir() {
                v.extend(walk(&e.path()));
            }
        }
    }
    v
}

#[test]
fn shortcuts_mode_moves_icons_only() {
    let f = Fixture::new("shortcuts");
    for n in ["Steam", "Discord", "Google Chrome", "Visual Studio Code", "Spotify", "Blender", "Notion"] {
        f.file(&format!("{n}.lnk"), "x");
    }
    f.file("taxes.pdf", "x");
    let before = f.tree();
    let _ = fomd::shell::ViewFactory::open(&fomd::shell::MockFactory(f.view.clone())).unwrap().items();
    let pdf_key = f.desktop.join("taxes.pdf").to_string_lossy().to_string();
    let pdf_pos = f.positions()[&pdf_key];
    let mut e = f.engine();
    let out = e.organize(req(Mode::Shortcuts), &mut |_| {}).unwrap();
    assert!(matches!(out, Outcome::Preview(_)));
    assert_eq!(f.tree(), before, "shortcuts mode never moves files");
    assert_eq!(f.positions()[&pdf_key], pdf_pos, "unrelated files keep their position");
    let pos: Vec<Point> = f.positions().values().copied().collect();
    let uniq: std::collections::HashSet<_> = pos.iter().collect();
    assert_eq!(uniq.len(), pos.len(), "no overlapping icons");
    e.accept().unwrap();
}

#[test]
fn auto_arrange_requires_a_decision_and_is_restored() {
    let f = Fixture::new("autoarrange");
    f.file("Steam.lnk", "x");
    f.file("Discord.lnk", "x");
    f.view.state.lock().unwrap().info.auto_arrange = true;
    let mut e = f.engine();
    let out = e.organize(req(Mode::Shortcuts), &mut |_| {}).unwrap();
    assert!(matches!(out, Outcome::NeedsAutoArrangeDecision));
    let mut r = req(Mode::Shortcuts);
    r.auto_arrange = AutoArrangeChoice::TurnOffTemporarily;
    e.organize(r, &mut |_| {}).unwrap();
    assert!(!f.view.state.lock().unwrap().info.auto_arrange);
    e.cancel().unwrap();
    assert!(f.view.state.lock().unwrap().info.auto_arrange, "auto-arrange restored on cancel");
}

#[test]
fn explorer_unavailable_for_positions_still_safe() {
    let f = Fixture::new("noexplorer");
    f.file("a.pdf", "x");
    f.file("b.pdf", "x");
    f.view.state.lock().unwrap().fail_set_positions = true;
    let before = f.tree();
    let mut e = f.engine();
    let out = e.organize(req(Mode::Folders), &mut |_| {}).unwrap();
    let Outcome::Preview(s) = out else { panic!() };
    assert!(s.warnings.iter().any(|w| w.contains("could not be repositioned")), "{:?}", s.warnings);
    e.cancel().unwrap();
    assert_eq!(f.tree(), before);
}

#[test]
fn extremely_cluttered_desktop() {
    let f = Fixture::new("clutter");
    let exts = ["pdf", "jpg", "png", "mp4", "zip", "docx", "mp3", "txt", "xlsx", "iso"];
    for i in 0..400 {
        f.file(&format!("file {i:03}.{}", exts[i % exts.len()]), "x");
    }
    for i in 0..60 {
        f.file(&format!("App {i}.lnk"), "x");
    }
    let before = f.tree();
    let mut e = f.engine_with(safe_fs(), HashMap::new());
    let out = e.organize(req(Mode::Feao), &mut |_| {}).unwrap();
    match out {
        Outcome::Preview(s) => assert!(!s.lines.is_empty()),
        Outcome::Cancelled(_) => {} // acceptable: no safe layout, nothing touched
        o => panic!("{o:?}"),
    }
    e.cancel().unwrap();
    assert_eq!(f.tree(), before);
}

#[test]
fn second_transaction_refused_while_one_is_pending() {
    let f = Fixture::new("double");
    f.file("a.pdf", "x");
    let mut e = f.engine();
    e.organize(req(Mode::Folders), &mut |_| {}).unwrap();
    let store = JournalStore::new(&f.appdata).unwrap();
    assert!(Transaction::begin(&store, &RealFs, Mode::Folders, f.desktop.clone(), vec![]).is_err());
    e.cancel().unwrap();
}
