//! Desktop scanner: merges what the desktop view shows with what is on disk.

use crate::error::Result;
use crate::metadata::MetadataProvider;
use crate::shell::{DesktopPaths, DesktopView};
use crate::types::{DesktopItem, ItemKind, ItemMeta, Origin, ViewInfo, ViewItem};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub info: ViewInfo,
    pub view_items: Vec<ViewItem>,
    pub items: Vec<DesktopItem>,
}

pub fn same_dir(a: &Path, b: &Path) -> bool {
    let n = |p: &Path| p.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase().replace('/', "\\");
    n(a) == n(b)
}

fn looks_like_path(s: &str) -> bool {
    let b = s.as_bytes();
    (b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':') || s.starts_with("\\\\") || s.starts_with('/')
}

const INSTALLER_HINTS: &[&str] = &["setup", "install", "installer", "update", "x64", "x86", "win64", "win32", "amd64", "_x64", "-x64"];

pub fn classify_kind(path: &Path, is_dir: bool) -> ItemKind {
    if is_dir {
        return ItemKind::Folder;
    }
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    match crate::util::extension_lower(&name).as_deref() {
        Some("lnk") => ItemKind::Shortcut,
        Some("url") | Some("website") => ItemKind::Url,
        Some("exe") if !INSTALLER_HINTS.iter().any(|h| name.contains(h)) => ItemKind::Executable,
        _ => ItemKind::File,
    }
}

#[cfg(windows)]
fn attrs(m: &std::fs::Metadata) -> (bool, bool, bool) {
    use std::os::windows::fs::MetadataExt;
    let a = m.file_attributes();
    (a & 0x2 != 0, a & 0x4 != 0, a & 0x400 != 0)
}

#[cfg(not(windows))]
fn attrs(m: &std::fs::Metadata) -> (bool, bool, bool) {
    (false, false, m.file_type().is_symlink())
}

/// Builds `DesktopItem`s for everything the view shows.
pub fn scan(view: &mut dyn DesktopView, paths: &DesktopPaths, meta: &dyn MetadataProvider, progress: &mut dyn FnMut(&str)) -> Result<Snapshot> {
    let info = view.info()?;
    let view_items = view.items()?;
    progress(&format!("Interrogating {} icons...", view_items.len()));
    meta.prepare();
    let mut items = Vec::with_capacity(view_items.len());
    for (id, vi) in view_items.iter().enumerate() {
        let pn = &vi.parsing_name;
        let (path, origin, kind, hidden, system, reparse) = if looks_like_path(pn) {
            let p = PathBuf::from(pn);
            let parent = p.parent().map(Path::to_path_buf).unwrap_or_default();
            let origin = if same_dir(&parent, &paths.user) { Origin::User } else { Origin::Public };
            match p.symlink_metadata() {
                Ok(m) => {
                    let (h, s, r) = attrs(&m);
                    // a junction/symlink to a folder reports is_dir() == false here; treat as folder-like but immovable
                    let is_dir = m.is_dir() || (r && p.is_dir());
                    (Some(p.clone()), origin, classify_kind(&p, is_dir), h, s, r)
                }
                Err(_) => (Some(p.clone()), origin, classify_kind(&p, false), false, false, false),
            }
        } else {
            (None, Origin::Virtual, ItemKind::Virtual, false, false, false)
        };
        let mut item = DesktopItem {
            id,
            parsing_name: pn.clone(),
            display_name: vi.display_name.clone(),
            path,
            kind,
            origin,
            position: Some(vi.position),
            hidden,
            system,
            reparse_point: reparse,
            meta: ItemMeta::default(),
        };
        meta.fill(&mut item);
        items.push(item);
    }
    Ok(Snapshot { info, view_items, items })
}
