//! Core data types shared by every module.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

impl Point {
    pub const fn new(x: i32, y: i32) -> Self {
        Point { x, y }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Size {
    pub w: i32,
    pub h: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Rect { left, top, right, bottom }
    }
    pub fn width(&self) -> i32 {
        self.right - self.left
    }
    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }
    pub fn contains_rect(&self, o: &Rect) -> bool {
        o.left >= self.left && o.top >= self.top && o.right <= self.right && o.bottom <= self.bottom
    }
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.left && p.x < self.right && p.y >= self.top && p.y < self.bottom
    }
    pub fn intersects(&self, o: &Rect) -> bool {
        self.left < o.right && o.left < self.right && self.top < o.bottom && o.top < self.bottom
    }
    pub fn intersection_area(&self, o: &Rect) -> i64 {
        let w = (self.right.min(o.right) - self.left.max(o.left)).max(0) as i64;
        let h = (self.bottom.min(o.bottom) - self.top.max(o.top)).max(0) as i64;
        w * h
    }
    pub fn area(&self) -> i64 {
        self.width().max(0) as i64 * self.height().max(0) as i64
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    Shortcut,
    Executable,
    File,
    Folder,
    Url,
    Virtual,
}

impl ItemKind {
    pub const ALL: [ItemKind; 6] =
        [ItemKind::Shortcut, ItemKind::Executable, ItemKind::File, ItemKind::Folder, ItemKind::Url, ItemKind::Virtual];
    pub fn as_str(&self) -> &'static str {
        match self {
            ItemKind::Shortcut => "shortcut",
            ItemKind::Executable => "executable",
            ItemKind::File => "file",
            ItemKind::Folder => "folder",
            ItemKind::Url => "url",
            ItemKind::Virtual => "virtual",
        }
    }
    pub fn index(&self) -> usize {
        Self::ALL.iter().position(|k| k == self).unwrap()
    }
    /// Application-like items are grouped on the desktop; file-like items go into folders.
    pub fn is_app(&self) -> bool {
        matches!(self, ItemKind::Shortcut | ItemKind::Executable | ItemKind::Url | ItemKind::Virtual)
    }
}

/// Where a desktop item physically lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    /// The user's own desktop folder (possibly OneDrive-redirected).
    User,
    /// C:\Users\Public\Desktop: shared with every user, never modified without authorization.
    Public,
    /// A shell namespace item without a filesystem path (Recycle Bin, This PC, ...).
    Virtual,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Games,
    Development,
    Creative,
    Productivity,
    Communication,
    Browsers,
    Media,
    Utilities,
    System,
    MiscApp,
    Documents,
    Images,
    Videos,
    Audio,
    Archives,
    Installers,
    School,
    CodeProject,
    MiscFile,
}

impl Category {
    /// Fixed order; equals the label order of the organizer model.
    pub const ALL: [Category; 19] = [
        Category::Games,
        Category::Development,
        Category::Creative,
        Category::Productivity,
        Category::Communication,
        Category::Browsers,
        Category::Media,
        Category::Utilities,
        Category::System,
        Category::MiscApp,
        Category::Documents,
        Category::Images,
        Category::Videos,
        Category::Audio,
        Category::Archives,
        Category::Installers,
        Category::School,
        Category::CodeProject,
        Category::MiscFile,
    ];
    pub const NUM_APP: usize = 10;

    pub fn index(&self) -> usize {
        *self as usize
    }
    pub fn from_index(i: usize) -> Category {
        Self::ALL[i]
    }
    pub fn is_app(&self) -> bool {
        self.index() < Self::NUM_APP
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            Category::Games => "games",
            Category::Development => "development",
            Category::Creative => "creative",
            Category::Productivity => "productivity",
            Category::Communication => "communication",
            Category::Browsers => "browsers",
            Category::Media => "media",
            Category::Utilities => "utilities",
            Category::System => "system",
            Category::MiscApp => "misc_app",
            Category::Documents => "documents",
            Category::Images => "images",
            Category::Videos => "videos",
            Category::Audio => "audio",
            Category::Archives => "archives",
            Category::Installers => "installers",
            Category::School => "school",
            Category::CodeProject => "code_project",
            Category::MiscFile => "misc_file",
        }
    }
    pub fn parse(s: &str) -> Option<Category> {
        Self::ALL.iter().copied().find(|c| c.as_str() == s)
    }
    /// Human-facing group title.
    pub fn title(&self) -> &'static str {
        match self {
            Category::Games => "Games",
            Category::Development => "Development",
            Category::Creative => "Creative",
            Category::Productivity => "Productivity",
            Category::Communication => "Communication",
            Category::Browsers => "Browsers",
            Category::Media => "Media",
            Category::Utilities => "Utilities",
            Category::System => "System",
            Category::MiscApp => "Miscellaneous",
            Category::Documents => "Documents",
            Category::Images => "Pictures",
            Category::Videos => "Videos",
            Category::Audio => "Music & Audio",
            Category::Archives => "Archives",
            Category::Installers => "Installers",
            Category::School => "School",
            Category::CodeProject => "Code Projects",
            Category::MiscFile => "Miscellaneous",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Placement {
    Pin,
    Group,
    FileAway,
}

impl Placement {
    pub const ALL: [Placement; 3] = [Placement::Pin, Placement::Group, Placement::FileAway];
    pub fn as_str(&self) -> &'static str {
        match self {
            Placement::Pin => "pin",
            Placement::Group => "group",
            Placement::FileAway => "file_away",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Shortcuts,
    Folders,
    Feao,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Grouping {
    Purpose,
    Usage,
    Color,
    Automatic,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    pub run_count: Option<u32>,
    pub last_used_days: Option<u32>,
}

/// A downsampled icon plus colour statistics.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IconInfo {
    /// 8x8 RGBA, row-major (256 bytes).
    pub mini: Vec<u8>,
    /// 8 hue bins (0°,45°,…) + 1 unsaturated bin, normalized to sum 1.
    pub hist: [f32; 9],
}

impl IconInfo {
    /// Dominant hue bin (0..=8, 8 = grays).
    pub fn dominant_bin(&self) -> usize {
        let mut best = 8;
        let mut bv = -1.0;
        for (i, v) in self.hist.iter().enumerate() {
            if *v > bv {
                bv = *v;
                best = i;
            }
        }
        best
    }

    /// Generic yellow folder icon for items that do not exist yet (folders FOMD will create).
    pub fn folder_placeholder() -> IconInfo {
        let mut mini = vec![0u8; 256];
        for y in 1..7 {
            for x in 0..8 {
                if y == 1 && x > 3 {
                    continue;
                }
                let i = (y * 8 + x) * 4;
                mini[i..i + 4].copy_from_slice(&[240, 200, 80, 255]);
            }
        }
        let mut hist = [0f32; 9];
        hist[1] = 1.0;
        IconInfo { mini, hist }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ItemMeta {
    pub target: Option<String>,
    pub arguments: Option<String>,
    pub exe: Option<String>,
    pub extension: Option<String>,
    pub publisher: Option<String>,
    pub description: Option<String>,
    pub folder_context: Vec<String>,
    pub usage: Option<Usage>,
    pub icon: Option<IconInfo>,
    pub size_bytes: Option<u64>,
    /// Shortcut whose local target is verifiably missing.
    pub broken: bool,
    /// Folder that looks like a software project (.git, Cargo.toml, package.json, ...).
    pub is_project_dir: bool,
    /// Hard evidence that the target is a game (e.g. `steam://`, `steamapps\common`, UnityPlayer.dll).
    #[serde(default)]
    pub game_evidence: Option<String>,
    /// For folders: what is inside, by file category (recursive, bounded).
    #[serde(default)]
    pub folder_profile: Option<FolderProfile>,
}

/// Bounded recursive summary of a folder's contents.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FolderProfile {
    /// Files counted per file category index (documents..misc_file, 9 entries).
    pub counts: [u32; 9],
    pub files: u32,
    pub dirs: u32,
    pub project_markers: Vec<String>,
    /// Subfolders that are themselves projects (a folder *of* projects).
    #[serde(default)]
    pub nested_projects: u32,
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DesktopItem {
    pub id: usize,
    /// Shell parsing name: a full path, or `::{GUID}` for virtual items.
    pub parsing_name: String,
    pub display_name: String,
    pub path: Option<PathBuf>,
    pub kind: ItemKind,
    pub origin: Origin,
    pub position: Option<Point>,
    pub hidden: bool,
    pub system: bool,
    pub reparse_point: bool,
    pub meta: ItemMeta,
}

impl DesktopItem {
    /// Items we may move on disk: user-owned, plain, not hidden/system, not links/junctions.
    pub fn movable(&self) -> bool {
        self.origin == Origin::User && self.path.is_some() && !self.hidden && !self.system && !self.reparse_point
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Monitor {
    /// Full monitor rectangle in desktop-view coordinates.
    pub full: Rect,
    /// Work area (excluding taskbar) in desktop-view coordinates.
    pub work: Rect,
    pub primary: bool,
    pub dpi: u32,
}

/// Static facts about the desktop view.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ViewInfo {
    /// Grid spacing (cell size) in pixels.
    pub spacing: Size,
    /// Icon bitmap size in pixels (e.g. 48 for "Medium icons" at 100%).
    pub icon_px: i32,
    pub auto_arrange: bool,
    pub snap_to_grid: bool,
    pub icons_hidden: bool,
    pub monitors: Vec<Monitor>,
}

/// One item as reported by the desktop view.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ViewItem {
    pub parsing_name: String,
    pub display_name: String,
    pub position: Point,
}

/// Simple RGB image (row-major, 3 bytes per pixel).
#[derive(Clone, Debug, PartialEq)]
pub struct RgbImage {
    pub w: usize,
    pub h: usize,
    pub data: Vec<u8>,
}

impl RgbImage {
    pub fn new(w: usize, h: usize, fill: [u8; 3]) -> Self {
        let mut data = Vec::with_capacity(w * h * 3);
        for _ in 0..w * h {
            data.extend_from_slice(&fill);
        }
        RgbImage { w, h, data }
    }
    pub fn get(&self, x: usize, y: usize) -> [u8; 3] {
        let i = (y * self.w + x) * 3;
        [self.data[i], self.data[i + 1], self.data[i + 2]]
    }
    pub fn set(&mut self, x: usize, y: usize, c: [u8; 3]) {
        let i = (y * self.w + x) * 3;
        self.data[i..i + 3].copy_from_slice(&c);
    }
    /// Area-average resize (used for wallpapers).
    pub fn resized(&self, nw: usize, nh: usize) -> RgbImage {
        let mut out = RgbImage::new(nw, nh, [0, 0, 0]);
        if self.w == 0 || self.h == 0 || nw == 0 || nh == 0 {
            return out;
        }
        for y in 0..nh {
            let y0 = y * self.h / nh;
            let y1 = ((y + 1) * self.h / nh).max(y0 + 1).min(self.h);
            for x in 0..nw {
                let x0 = x * self.w / nw;
                let x1 = ((x + 1) * self.w / nw).max(x0 + 1).min(self.w);
                let mut acc = [0u32; 3];
                let mut n = 0u32;
                for yy in y0..y1 {
                    for xx in x0..x1 {
                        let p = self.get(xx, yy);
                        acc[0] += p[0] as u32;
                        acc[1] += p[1] as u32;
                        acc[2] += p[2] as u32;
                        n += 1;
                    }
                }
                out.set(x, y, [(acc[0] / n) as u8, (acc[1] / n) as u8, (acc[2] / n) as u8]);
            }
        }
        out
    }

    /// Writes a 24-bit BMP (diagnostics only).
    pub fn to_bmp(&self) -> Vec<u8> {
        let row = (self.w * 3 + 3) & !3;
        let size = 54 + row * self.h;
        let mut b = Vec::with_capacity(size);
        b.extend_from_slice(b"BM");
        b.extend_from_slice(&(size as u32).to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&54u32.to_le_bytes());
        b.extend_from_slice(&40u32.to_le_bytes());
        b.extend_from_slice(&(self.w as i32).to_le_bytes());
        b.extend_from_slice(&(self.h as i32).to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&24u16.to_le_bytes());
        b.extend_from_slice(&[0u8; 24]);
        for y in (0..self.h).rev() {
            for x in 0..self.w {
                let p = self.get(x, y);
                b.extend_from_slice(&[p[2], p[1], p[0]]);
            }
            b.extend(std::iter::repeat(0u8).take(row - self.w * 3));
        }
        b
    }
}
