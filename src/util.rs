//! Small helpers: hashing, colour math, time, temporary directories for tests.

use std::path::{Path, PathBuf};

/// FNV-1a 32-bit. Must match `training/common/fomd_features.py`.
pub fn fnv1a32(bytes: &[u8]) -> u32 {
    let mut h: u32 = 0x811c9dc5;
    for b in bytes {
        h ^= *b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

pub fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// RGB (0..255) → (hue degrees, saturation 0..1, value 0..1).
pub fn rgb_to_hsv(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let r = r as f32 / 255.0;
    let g = g as f32 / 255.0;
    let b = b as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d <= 1e-6 {
        0.0
    } else if max == r {
        60.0 * (((g - b) / d).rem_euclid(6.0))
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    let s = if max <= 1e-6 { 0.0 } else { d / max };
    (h, s, max)
}

/// Normalized 9-bin colour histogram from RGBA pixels (8 hue bins + grays).
pub fn hue_histogram(rgba: &[u8]) -> [f32; 9] {
    let mut hist = [0f32; 9];
    let mut total = 0f32;
    for px in rgba.chunks_exact(4) {
        let a = px[3] as f32 / 255.0;
        if a < 0.25 {
            continue;
        }
        let (h, s, v) = rgb_to_hsv(px[0], px[1], px[2]);
        let bin = if s < 0.22 || v < 0.15 { 8 } else { (((h + 22.5) / 45.0) as usize) % 8 };
        hist[bin] += a;
        total += a;
    }
    if total > 0.0 {
        for v in hist.iter_mut() {
            *v /= total;
        }
    } else {
        hist[8] = 1.0;
    }
    hist
}

pub const HUE_BIN_NAMES: [&str; 9] = ["Reds", "Oranges", "Yellows", "Greens", "Teals", "Blues", "Purples", "Pinks", "Grays"];

/// Relative luminance 0..1 (sRGB approximation, good enough for contrast checks).
pub fn luma(c: [u8; 3]) -> f32 {
    (0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32) / 255.0
}

/// Stable, collision-resistant-enough id for a transaction.
pub fn new_txn_id() -> String {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    format!("{}-{:08x}", t.as_secs(), (t.subsec_nanos() ^ std::process::id().wrapping_mul(2654435761)))
}

/// Removes the last extension from a file name (`report.final.pdf` → `report.final`).
pub fn file_stem(name: &str) -> &str {
    match name.rfind('.') {
        Some(i) if i > 0 => &name[..i],
        _ => name,
    }
}

pub fn extension_lower(name: &str) -> Option<String> {
    match name.rfind('.') {
        Some(i) if i > 0 && i + 1 < name.len() => Some(name[i + 1..].to_lowercase()),
        _ => None,
    }
}

/// Picks `dir/name`, or `dir/name (2)`, `dir/name (3)`… until `exists` says it is free.
/// Never returns a path that `exists` reports as taken.
pub fn unique_path(dir: &Path, name: &str, is_dir: bool, exists: &dyn Fn(&Path) -> bool) -> PathBuf {
    let first = dir.join(name);
    if !exists(&first) {
        return first;
    }
    let (stem, ext) = if is_dir {
        (name.to_string(), String::new())
    } else {
        match name.rfind('.') {
            Some(i) if i > 0 => (name[..i].to_string(), name[i..].to_string()),
            _ => (name.to_string(), String::new()),
        }
    };
    for n in 2..10_000 {
        let p = dir.join(format!("{stem} ({n}){ext}"));
        if !exists(&p) {
            return p;
        }
    }
    dir.join(format!("{stem} ({}){ext}", new_txn_id()))
}

/// A temporary directory that is deleted on drop. Used by tests so destructive
/// operations never touch the developer's real desktop.
pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    pub fn new(tag: &str) -> std::io::Result<TempDir> {
        let base = std::env::temp_dir().join("fomd-tests");
        std::fs::create_dir_all(&base)?;
        for i in 0..1000u32 {
            let p = base.join(format!("{tag}-{}-{}-{i}", std::process::id(), unix_now()));
            match std::fs::create_dir(&p) {
                Ok(()) => return Ok(TempDir { path: p }),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::other("could not create temp dir"))
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// CRC-32 (IEEE), used to verify embedded model files.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (!(crc & 1)).wrapping_add(1);
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fnv_known() {
        assert_eq!(fnv1a32(b""), 0x811c9dc5);
        assert_eq!(fnv1a32(b"a"), 0xe40c292c);
    }
    #[test]
    fn crc_known() {
        assert_eq!(crc32(b"123456789"), 0xCBF43926);
    }
    #[test]
    fn unique_names() {
        let taken = |p: &Path| p.ends_with("a.txt") || p.ends_with("a (2).txt");
        assert!(unique_path(Path::new("x"), "a.txt", false, &taken).ends_with("a (3).txt"));
        let none = |_: &Path| false;
        assert!(unique_path(Path::new("x"), "Ünïcødé 名前.txt", false, &none).ends_with("Ünïcødé 名前.txt"));
    }
}
