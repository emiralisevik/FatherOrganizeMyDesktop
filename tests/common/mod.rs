//! Shared test fixtures. Every destructive test runs inside a fresh temporary
//! directory with a mocked desktop view; nothing touches the real desktop.

#![allow(dead_code)]

use fomd::engine::Engine;
use fomd::inspector::{analytic::CRITERIA, verdict, Evaluation, Judge, Scene, ScoreSource};
use fomd::metadata::BasicMetadata;
use fomd::shell::{DesktopPaths, MockFactory, MockView, SolidWallpaper};
use fomd::txn::fsops::{FileSystem, Fingerprint, RealFs};
use fomd::txn::JournalStore;
use fomd::types::{Monitor, Rect, Size, ViewInfo};
use fomd::util::TempDir;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub fn view_info() -> ViewInfo {
    ViewInfo {
        spacing: Size { w: 75, h: 100 },
        icon_px: 48,
        auto_arrange: false,
        snap_to_grid: true,
        icons_hidden: false,
        monitors: vec![Monitor { full: Rect::new(0, 0, 1920, 1080), work: Rect::new(0, 0, 1920, 1040), primary: true, dpi: 96 }],
    }
}

pub struct Fixture {
    pub tmp: TempDir,
    pub desktop: PathBuf,
    pub appdata: PathBuf,
    pub view: MockView,
}

impl Fixture {
    pub fn new(tag: &str) -> Fixture {
        let tmp = TempDir::new(tag).unwrap();
        let desktop = tmp.path().join("Desktop");
        let appdata = tmp.path().join("AppData");
        std::fs::create_dir_all(&desktop).unwrap();
        std::fs::create_dir_all(&appdata).unwrap();
        let view = MockView::new(view_info(), vec![desktop.clone()]);
        Fixture { tmp, desktop, appdata, view }
    }

    pub fn file(&self, name: &str, body: &str) -> PathBuf {
        let p = self.desktop.join(name);
        std::fs::write(&p, body).unwrap();
        // pretend files were written a while ago (plan skips files modified in the last minute)
        let old = std::time::SystemTime::now() - Duration::from_secs(3600);
        let f = std::fs::File::options().write(true).open(&p).unwrap();
        f.set_modified(old).unwrap();
        p
    }

    pub fn dir(&self, name: &str, children: &[&str]) -> PathBuf {
        let p = self.desktop.join(name);
        std::fs::create_dir_all(&p).unwrap();
        for c in children {
            if c.ends_with('/') {
                std::fs::create_dir_all(p.join(c.trim_end_matches('/'))).unwrap();
            } else {
                std::fs::write(p.join(c), "x").unwrap();
            }
        }
        p
    }

    pub fn engine_with(&self, fs: Arc<dyn FileSystem>, shortcuts: HashMap<String, (String, bool)>) -> Engine {
        let mut e = Engine::new(
            fs,
            Arc::new(MockFactory(self.view.clone())),
            Arc::new(BasicMetadata { shortcuts }),
            Arc::new(SolidWallpaper([30, 60, 120])),
            DesktopPaths { user: self.desktop.clone(), public: None },
            JournalStore::new(&self.appdata).unwrap(),
        );
        e.view_settle = Duration::from_millis(200);
        e
    }

    pub fn engine(&self) -> Engine {
        self.engine_with(Arc::new(RealFs), HashMap::new())
    }

    /// Sorted list of every path under the desktop (relative), for exact comparisons.
    pub fn tree(&self) -> Vec<String> {
        let mut out = Vec::new();
        fn walk(base: &Path, p: &Path, out: &mut Vec<String>) {
            for e in std::fs::read_dir(p).unwrap().flatten() {
                let rel = e.path().strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
                out.push(rel);
                if e.file_type().unwrap().is_dir() {
                    walk(base, &e.path(), out);
                }
            }
        }
        walk(&self.desktop, &self.desktop, &mut out);
        out.sort();
        out
    }

    pub fn positions(&self) -> HashMap<String, fomd::types::Point> {
        self.view.state.lock().unwrap().positions.clone()
    }
}

/// A judge that returns scripted overall scores, in order, then repeats the last.
pub struct ScriptedJudge {
    pub scores: Vec<f32>,
    pub calls: Arc<AtomicUsize>,
}

impl Judge for ScriptedJudge {
    fn evaluate(&self, scene: &Scene) -> Evaluation {
        let i = self.calls.fetch_add(1, Ordering::SeqCst);
        let s = *self.scores.get(i).unwrap_or(self.scores.last().unwrap());
        let mut arr = [s; 10];
        arr[1] = if s < 0.6 { 0.3 } else { 0.9 }; // drive a "cramped" suggestion when failing
        let geo_items: Vec<fomd::inspector::geometry::GeoItem> = scene.items.iter().map(|i| fomd::inspector::geometry::GeoItem { key: &i.key, pos: i.pos }).collect();
        let geometry = fomd::inspector::geometry::check(&geo_items, scene.planned, scene.monitors, scene.cell_w, scene.cell_h, scene.icon_px);
        let _ = CRITERIA;
        verdict(arr, geometry, 0.62, 0.3, None, ScoreSource::AnalyticFallback, vec![])
    }
}

/// Real filesystem that fails the Nth mutating call with a chosen OS error.
pub struct FaultyFs {
    pub inner: RealFs,
    pub fail_at: usize,
    pub os_error: i32,
    pub count: Mutex<usize>,
    pub fail_recycle: bool,
}

impl FaultyFs {
    pub fn new(fail_at: usize, os_error: i32) -> FaultyFs {
        FaultyFs { inner: RealFs, fail_at, os_error, count: Mutex::new(0), fail_recycle: false }
    }
    fn tick(&self) -> io::Result<()> {
        let mut c = self.count.lock().unwrap();
        *c += 1;
        if *c == self.fail_at {
            return Err(io::Error::from_raw_os_error(self.os_error));
        }
        Ok(())
    }
}

impl FileSystem for FaultyFs {
    fn move_no_replace(&self, s: &Path, d: &Path) -> io::Result<()> {
        self.tick()?;
        self.inner.move_no_replace(s, d)
    }
    fn move_allow_copy(&self, s: &Path, d: &Path) -> io::Result<()> {
        self.tick()?;
        self.inner.move_allow_copy(s, d)
    }
    fn create_dir(&self, p: &Path) -> io::Result<()> {
        self.tick()?;
        self.inner.create_dir(p)
    }
    fn create_dir_all(&self, p: &Path) -> io::Result<()> {
        self.inner.create_dir_all(p)
    }
    fn remove_empty_dir(&self, p: &Path) -> io::Result<()> {
        self.inner.remove_empty_dir(p)
    }
    fn exists(&self, p: &Path) -> bool {
        self.inner.exists(p)
    }
    fn is_reparse_point(&self, p: &Path) -> bool {
        self.inner.is_reparse_point(p)
    }
    fn fingerprint(&self, p: &Path) -> Option<Fingerprint> {
        self.inner.fingerprint(p)
    }
    fn recycle(&self, p: &Path) -> io::Result<()> {
        if self.fail_recycle {
            return Err(io::Error::new(io::ErrorKind::Unsupported, "no recycle bin in tests"));
        }
        // Tests never recycle for real: "recycle" into a sibling bin folder.
        let bin = p.parent().unwrap().parent().unwrap().join("_test_recycle_bin");
        std::fs::create_dir_all(&bin)?;
        std::fs::rename(p, bin.join(p.file_name().unwrap()))
    }
    fn free_space(&self, p: &Path) -> Option<u64> {
        self.inner.free_space(p)
    }
    fn same_volume(&self, a: &Path, b: &Path) -> bool {
        self.inner.same_volume(a, b)
    }
    fn is_dir_writable(&self, p: &Path) -> bool {
        self.inner.is_dir_writable(p)
    }
}

/// FaultyFs that never fails: real moves, fake recycle bin.
pub fn safe_fs() -> Arc<dyn FileSystem> {
    Arc::new(FaultyFs::new(usize::MAX, 0))
}
