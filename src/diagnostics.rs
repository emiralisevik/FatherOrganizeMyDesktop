//! Local diagnostics: a small rotating log and optional preview dumps.
//! Nothing is ever sent anywhere.

use crate::types::RgbImage;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

static DIR: OnceLock<PathBuf> = OnceLock::new();
static COUNTER: AtomicUsize = AtomicUsize::new(0);

pub fn init(dir: PathBuf) {
    let _ = std::fs::create_dir_all(&dir);
    let log = dir.join("fomd.log");
    if log.metadata().map(|m| m.len() > 1_000_000).unwrap_or(false) {
        let _ = std::fs::rename(&log, dir.join("fomd.old.log"));
    }
    let _ = DIR.set(dir);
}

pub fn dir() -> Option<&'static PathBuf> {
    DIR.get()
}

pub fn log(msg: &str) {
    if let Some(d) = DIR.get() {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(d.join("fomd.log")) {
            let _ = writeln!(f, "[{}] {}", crate::util::unix_now(), msg);
        }
    }
    if std::env::var_os("FOMD_STDERR").is_some() {
        eprintln!("{msg}");
    }
}

pub fn debug_enabled() -> bool {
    std::env::var_os("FOMD_DEBUG").is_some()
}

/// Writes the Inspector's view of a candidate as BMP (FOMD_DEBUG=1 only).
pub fn save_preview(img: &RgbImage, monitor: usize) {
    if let Some(d) = DIR.get() {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let p = d.join("previews");
        let _ = std::fs::create_dir_all(&p);
        let _ = std::fs::write(p.join(format!("candidate-{n:03}-m{monitor}.bmp")), img.to_bmp());
    }
}
