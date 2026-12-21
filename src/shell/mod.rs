//! Windows Shell integration behind traits, so the engine can run against a
//! mocked desktop in tests.

#[cfg(windows)]
pub mod win;
#[cfg(windows)]
pub mod wallpaper;

use crate::error::Result;
use crate::types::{Point, RgbImage, ViewInfo, ViewItem};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// The live desktop icon view.
pub trait DesktopView {
    fn info(&mut self) -> Result<ViewInfo>;
    fn items(&mut self) -> Result<Vec<ViewItem>>;
    /// Moves icons. Returns how many were positioned. Unknown keys are ignored.
    fn set_positions(&mut self, positions: &[(String, Point)]) -> Result<usize>;
    fn set_auto_arrange(&mut self, enabled: bool) -> Result<()>;
}

pub trait ViewFactory: Send + Sync {
    fn open(&self) -> Result<Box<dyn DesktopView>>;
}

pub trait WallpaperSource: Send + Sync {
    /// Wallpaper for monitor `index` (same order as ViewInfo::monitors), roughly `w`x`h`.
    fn wallpaper(&self, index: usize, w: usize, h: usize) -> RgbImage;
}

#[derive(Clone, Debug)]
pub struct DesktopPaths {
    pub user: PathBuf,
    pub public: Option<PathBuf>,
}

impl DesktopPaths {
    #[cfg(windows)]
    pub fn detect() -> Result<DesktopPaths> {
        win::desktop_paths()
    }
}

// ---------------------------------------------------------------- mock ---

/// In-memory desktop view used by tests. It mirrors a real directory listing,
/// the way Explorer would, plus any virtual items.
#[derive(Clone)]
pub struct MockView {
    pub state: Arc<Mutex<MockState>>,
}

pub struct MockState {
    pub info: ViewInfo,
    pub dirs: Vec<PathBuf>,
    pub virtual_items: Vec<(String, String)>,
    pub positions: HashMap<String, Point>,
    pub fail_set_positions: bool,
    pub set_calls: usize,
}

impl MockView {
    pub fn new(info: ViewInfo, dirs: Vec<PathBuf>) -> MockView {
        MockView {
            state: Arc::new(Mutex::new(MockState { info, dirs, virtual_items: vec![], positions: HashMap::new(), fail_set_positions: false, set_calls: 0 })),
        }
    }

    /// Places items the way Explorer does for new items: first free grid cell, column-major.
    fn next_free(st: &MockState) -> Point {
        let m = &st.info.monitors[0];
        let (cw, ch) = (st.info.spacing.w, st.info.spacing.h);
        let cols = m.work.width() / cw;
        let rows = m.work.height() / ch;
        for c in 0..cols {
            for r in 0..rows {
                let p = Point::new(m.work.left + c * cw, m.work.top + 2 + r * ch);
                if !st.positions.values().any(|q| *q == p) {
                    return p;
                }
            }
        }
        Point::new(m.work.left, m.work.top + 2)
    }
}

impl DesktopView for MockView {
    fn info(&mut self) -> Result<ViewInfo> {
        Ok(self.state.lock().unwrap().info.clone())
    }
    fn items(&mut self) -> Result<Vec<ViewItem>> {
        let mut st = self.state.lock().unwrap();
        let mut names: Vec<(String, String)> = st.virtual_items.clone();
        for d in st.dirs.clone() {
            if let Ok(rd) = std::fs::read_dir(&d) {
                let mut v: Vec<_> = rd.flatten().collect();
                v.sort_by_key(|e| e.file_name());
                for e in v {
                    let p = e.path();
                    let disp = e.file_name().to_string_lossy().to_string();
                    let disp = disp.strip_suffix(".lnk").map(String::from).unwrap_or(disp);
                    names.push((p.to_string_lossy().to_string(), disp));
                }
            }
        }
        st.positions.retain(|k, _| names.iter().any(|(n, _)| n == k));
        let mut out = Vec::new();
        for (key, disp) in names {
            let pos = match st.positions.get(&key) {
                Some(p) => *p,
                None => {
                    let p = Self::next_free(&st);
                    st.positions.insert(key.clone(), p);
                    p
                }
            };
            out.push(ViewItem { parsing_name: key, display_name: disp, position: pos });
        }
        Ok(out)
    }
    fn set_positions(&mut self, positions: &[(String, Point)]) -> Result<usize> {
        let mut st = self.state.lock().unwrap();
        st.set_calls += 1;
        if st.fail_set_positions {
            return Err(crate::error::Error::new("mock: explorer unavailable"));
        }
        let mut n = 0;
        for (k, p) in positions {
            if st.positions.contains_key(k) {
                st.positions.insert(k.clone(), *p);
                n += 1;
            }
        }
        Ok(n)
    }
    fn set_auto_arrange(&mut self, enabled: bool) -> Result<()> {
        self.state.lock().unwrap().info.auto_arrange = enabled;
        Ok(())
    }
}

pub struct MockFactory(pub MockView);

impl ViewFactory for MockFactory {
    fn open(&self) -> Result<Box<dyn DesktopView>> {
        Ok(Box::new(self.0.clone()))
    }
}

pub struct SolidWallpaper(pub [u8; 3]);

impl WallpaperSource for SolidWallpaper {
    fn wallpaper(&self, _i: usize, w: usize, h: usize) -> RgbImage {
        RgbImage::new(w.max(1), h.max(1), self.0)
    }
}
