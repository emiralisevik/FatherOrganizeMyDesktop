//! Filesystem operations behind a trait so tests can inject failures.
//! The real implementation never overwrites and never permanently deletes.

use std::io;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Fingerprint {
    pub size: u64,
    pub modified: u64,
    pub is_dir: bool,
}

pub trait FileSystem: Send + Sync {
    /// Atomic rename on the same volume; fails if `dst` exists.
    fn move_no_replace(&self, src: &Path, dst: &Path) -> io::Result<()>;
    /// Like `move_no_replace` but may copy+delete across volumes (staging only).
    fn move_allow_copy(&self, src: &Path, dst: &Path) -> io::Result<()>;
    fn create_dir(&self, p: &Path) -> io::Result<()>;
    fn create_dir_all(&self, p: &Path) -> io::Result<()>;
    /// Removes a directory only if it is empty.
    fn remove_empty_dir(&self, p: &Path) -> io::Result<()>;
    /// Exists, without following symlinks/junctions.
    fn exists(&self, p: &Path) -> bool;
    fn is_reparse_point(&self, p: &Path) -> bool;
    fn fingerprint(&self, p: &Path) -> Option<Fingerprint>;
    /// Sends to the Recycle Bin. Must refuse (error) rather than permanently delete.
    fn recycle(&self, p: &Path) -> io::Result<()>;
    fn free_space(&self, p: &Path) -> Option<u64>;
    fn same_volume(&self, a: &Path, b: &Path) -> bool;
    fn is_dir_writable(&self, p: &Path) -> bool;
}

/// Errors that mean "this one item is busy or protected": skip it, keep going.
pub fn is_skippable(e: &io::Error) -> bool {
    matches!(e.raw_os_error(), Some(5) | Some(32) | Some(33) | Some(1224)) || e.kind() == io::ErrorKind::PermissionDenied
}

pub fn is_already_exists(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::AlreadyExists || matches!(e.raw_os_error(), Some(80) | Some(183))
}

pub struct RealFs;

fn mtime(m: &std::fs::Metadata) -> u64 {
    m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0)
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetFileAttributesW, GetVolumePathNameW, MoveFileExW, FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_REPARSE_POINT,
        INVALID_FILE_ATTRIBUTES, MOVEFILE_COPY_ALLOWED, MOVEFILE_WRITE_THROUGH,
    };
    use windows::Win32::UI::Shell::{SHFileOperationW, SHQueryRecycleBinW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING, FO_DELETE, SHFILEOPSTRUCTW, SHQUERYRBINFO};

    pub fn wide(p: &Path) -> Vec<u16> {
        p.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
    }

    pub fn mv(src: &Path, dst: &Path, copy: bool) -> io::Result<()> {
        let s = wide(src);
        let d = wide(dst);
        let mut flags = MOVEFILE_WRITE_THROUGH;
        if copy {
            flags |= MOVEFILE_COPY_ALLOWED;
        }
        // No MOVEFILE_REPLACE_EXISTING: an existing destination is an error, never overwritten.
        unsafe { MoveFileExW(PCWSTR(s.as_ptr()), PCWSTR(d.as_ptr()), flags) }.map_err(|e| io::Error::from_raw_os_error(e.code().0 & 0xFFFF))
    }

    pub fn attrs(p: &Path) -> Option<u32> {
        let w = wide(p);
        let a = unsafe { GetFileAttributesW(PCWSTR(w.as_ptr())) };
        if a == INVALID_FILE_ATTRIBUTES {
            None
        } else {
            Some(a)
        }
    }

    pub fn reparse(p: &Path) -> bool {
        attrs(p).map(|a| a & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0).unwrap_or(false)
    }

    pub fn readonly_dir(p: &Path) -> bool {
        // On directories the read-only bit is mostly a shell hint; real ACL failures
        // are caught when the move is attempted (and treated as skippable).
        attrs(p).map(|a| a & FILE_ATTRIBUTE_READONLY.0 != 0 && false).unwrap_or(true)
    }

    pub fn volume(p: &Path) -> Option<String> {
        let w = wide(p);
        let mut buf = [0u16; 1024];
        unsafe { GetVolumePathNameW(PCWSTR(w.as_ptr()), &mut buf) }.ok()?;
        let n = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..n]).to_lowercase())
    }

    pub fn free(p: &Path) -> Option<u64> {
        let w = wide(p);
        let mut avail = 0u64;
        unsafe { GetDiskFreeSpaceExW(PCWSTR(w.as_ptr()), Some(&mut avail), None, None) }.ok()?;
        Some(avail)
    }

    pub fn recycle(p: &Path) -> io::Result<()> {
        // Refuse if this volume has no Recycle Bin (it would be a permanent delete).
        let root = volume(p).ok_or_else(|| io::Error::other("no volume"))?;
        let rw: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
        let mut info = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
        if unsafe { SHQueryRecycleBinW(PCWSTR(rw.as_ptr()), &mut info) }.is_err() {
            return Err(io::Error::new(io::ErrorKind::Unsupported, "volume has no Recycle Bin; item kept"));
        }
        // SHFileOperation needs a double-NUL-terminated list.
        let mut from: Vec<u16> = p.as_os_str().encode_wide().collect();
        from.push(0);
        from.push(0);
        let mut op = SHFILEOPSTRUCTW {
            wFunc: FO_DELETE,
            pFrom: PCWSTR(from.as_ptr()),
            fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI | FOF_WANTNUKEWARNING).0 as u16,
            ..Default::default()
        };
        let r = unsafe { SHFileOperationW(&mut op) };
        if r != 0 || op.fAnyOperationsAborted.as_bool() {
            return Err(io::Error::other(format!("recycle failed (code {r})")));
        }
        Ok(())
    }
}

impl FileSystem for RealFs {
    fn move_no_replace(&self, src: &Path, dst: &Path) -> io::Result<()> {
        #[cfg(windows)]
        {
            win::mv(src, dst, false)
        }
        #[cfg(not(windows))]
        {
            if dst.symlink_metadata().is_ok() {
                return Err(io::Error::new(io::ErrorKind::AlreadyExists, "destination exists"));
            }
            std::fs::rename(src, dst)
        }
    }
    fn move_allow_copy(&self, src: &Path, dst: &Path) -> io::Result<()> {
        #[cfg(windows)]
        {
            win::mv(src, dst, true)
        }
        #[cfg(not(windows))]
        {
            self.move_no_replace(src, dst)
        }
    }
    fn create_dir(&self, p: &Path) -> io::Result<()> {
        std::fs::create_dir(p)
    }
    fn create_dir_all(&self, p: &Path) -> io::Result<()> {
        std::fs::create_dir_all(p)
    }
    fn remove_empty_dir(&self, p: &Path) -> io::Result<()> {
        if self.is_reparse_point(p) {
            return Err(io::Error::other("refusing to remove a reparse point"));
        }
        std::fs::remove_dir(p) // fails on non-empty directories by design
    }
    fn exists(&self, p: &Path) -> bool {
        p.symlink_metadata().is_ok()
    }
    fn is_reparse_point(&self, p: &Path) -> bool {
        #[cfg(windows)]
        {
            win::reparse(p)
        }
        #[cfg(not(windows))]
        {
            p.symlink_metadata().map(|m| m.file_type().is_symlink()).unwrap_or(false)
        }
    }
    fn fingerprint(&self, p: &Path) -> Option<Fingerprint> {
        let m = p.symlink_metadata().ok()?;
        Some(Fingerprint { size: if m.is_dir() { 0 } else { m.len() }, modified: mtime(&m), is_dir: m.is_dir() })
    }
    fn recycle(&self, p: &Path) -> io::Result<()> {
        #[cfg(windows)]
        {
            win::recycle(p)
        }
        #[cfg(not(windows))]
        {
            let _ = p;
            Err(io::Error::new(io::ErrorKind::Unsupported, "no recycle bin on this platform"))
        }
    }
    fn free_space(&self, p: &Path) -> Option<u64> {
        #[cfg(windows)]
        {
            win::free(p)
        }
        #[cfg(not(windows))]
        {
            let _ = p;
            None
        }
    }
    fn same_volume(&self, a: &Path, b: &Path) -> bool {
        #[cfg(windows)]
        {
            match (win::volume(a), win::volume(b)) {
                (Some(x), Some(y)) => x == y,
                _ => false,
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (a, b);
            true
        }
    }
    fn is_dir_writable(&self, p: &Path) -> bool {
        #[cfg(windows)]
        {
            !win::readonly_dir(p)
        }
        #[cfg(not(windows))]
        {
            p.metadata().map(|m| !m.permissions().readonly()).unwrap_or(false)
        }
    }
}
