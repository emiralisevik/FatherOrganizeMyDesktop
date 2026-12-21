//! Local metadata extraction: shortcut targets, version resources, .url files,
//! folder contents, usage statistics and icons. Nothing leaves the machine.

use crate::types::{DesktopItem, IconInfo, ItemKind, ItemMeta, Usage};
use std::collections::HashMap;
use std::path::Path;

pub trait MetadataProvider: Send + Sync {
    /// Fills `item.meta` (kind/path/display name are already set).
    fn fill(&self, item: &mut DesktopItem);
    /// Called once per scan so providers can load usage tables etc.
    fn prepare(&self) {}
}

/// Portable metadata: extensions, sizes, folder listings, .url parsing.
/// The Windows provider builds on this.
pub fn basic_meta(item: &mut DesktopItem) {
    let Some(path) = item.path.clone() else { return };
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    match item.kind {
        ItemKind::File | ItemKind::Executable => {
            item.meta.extension = crate::util::extension_lower(&name);
            item.meta.size_bytes = path.symlink_metadata().ok().map(|m| m.len());
            if item.kind == ItemKind::Executable {
                item.meta.exe = Some(name.clone());
            }
        }
        ItemKind::Folder => {
            if !item.reparse_point {
                item.meta.folder_context = list_dir(&path, 12);
                let profile = folder_profile(&path);
                item.meta.is_project_dir = !profile.project_markers.is_empty() || crate::organizer::rules::is_project_folder(&item.meta.folder_context);
                item.meta.folder_profile = Some(profile);
            }
        }
        ItemKind::Url => {
            if let Ok(text) = std::fs::read(&path) {
                let text = String::from_utf8_lossy(&text);
                for line in text.lines() {
                    if let Some(u) = line.trim().strip_prefix("URL=") {
                        item.meta.target = Some(u.trim().to_string());
                    } else if let Some(i) = line.trim().strip_prefix("IconFile=") {
                        // Steam/Epic .url shortcuts point their icon into the game library
                        if game_path_evidence(i).is_some() {
                            item.meta.game_evidence = game_path_evidence(i);
                        }
                    }
                }
            }
            if let Some(t) = &item.meta.target {
                if let Some(e) = game_url_evidence(t) {
                    item.meta.game_evidence = Some(e);
                }
            }
        }
        _ => {}
    }
}

/// First `n` entries of a directory, sorted, without following links.
pub fn list_dir(p: &Path, n: usize) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(p).map(|rd| rd.flatten().take(200).map(|e| e.file_name().to_string_lossy().to_string()).collect()).unwrap_or_default();
    v.sort_by_key(|s| s.to_lowercase());
    // markers first so project detection sees them even in big folders
    v.sort_by_key(|s| {
        let l = s.to_lowercase();
        !matches!(l.as_str(), ".git" | "cargo.toml" | "package.json" | "pyproject.toml" | "src" | "readme.md" | "go.mod" | "makefile")
    });
    v.truncate(n);
    v
}

/// Test/portable provider: basic metadata plus an injectable shortcut table
/// (`path → (target, broken)`).
#[derive(Default)]
pub struct BasicMetadata {
    pub shortcuts: HashMap<String, (String, bool)>,
}

impl MetadataProvider for BasicMetadata {
    fn fill(&self, item: &mut DesktopItem) {
        basic_meta(item);
        if item.kind == ItemKind::Shortcut {
            if let Some((t, broken)) = self.shortcuts.get(&item.parsing_name) {
                item.meta.target = Some(t.clone());
                item.meta.exe = Path::new(t).file_name().map(|s| s.to_string_lossy().to_string());
                item.meta.broken = *broken;
            }
        }
        if item.meta.icon.is_none() {
            item.meta.icon = Some(synthetic_icon(&item.display_name));
        }
    }
}

/// Deterministic placeholder icon (tests, and items whose icon cannot be read).
pub fn synthetic_icon(seed: &str) -> IconInfo {
    let h = crate::util::fnv1a32(seed.as_bytes());
    let c = [(h & 0xFF) as u8, ((h >> 8) & 0xFF) as u8, ((h >> 16) & 0xFF) as u8, 255];
    let mut mini = Vec::with_capacity(256);
    for _ in 0..64 {
        mini.extend_from_slice(&c);
    }
    let hist = crate::util::hue_histogram(&mini);
    IconInfo { mini, hist }
}

/// Launcher URL schemes that only ever start games.
pub fn game_url_evidence(url: &str) -> Option<String> {
    let u = url.trim().to_lowercase();
    for (p, what) in [
        ("steam://rungameid/", "launched by a Steam URL"),
        ("steam://run/", "launched by a Steam URL"),
        ("com.epicgames.launcher://apps/", "Epic Games URL"),
        ("uplay://launch/", "Ubisoft game URL"),
        ("origin2://game/", "EA game URL"),
        ("battlenet://", "Battle.net game URL"),
        ("roblox://", "Roblox URL"),
        ("riotclient://", "Riot game URL"),
        ("heroic://launch", "Heroic game URL"),
    ] {
        if u.starts_with(p) {
            return Some(what.to_string());
        }
    }
    None
}

/// Install locations that only contain games.
pub fn game_path_evidence(path: &str) -> Option<String> {
    let p = path.to_lowercase().replace('/', "\\");
    for (needle, what) in [
        ("\\steamapps\\common\\", "installed in a Steam library"),
        ("\\steam\\steamapps\\", "installed in a Steam library"),
        ("\\epic games\\", "installed by Epic Games"),
        ("\\riot games\\", "installed by Riot"),
        ("\\gog galaxy\\games\\", "installed by GOG"),
        ("\\gog games\\", "installed by GOG"),
        ("\\xboxgames\\", "installed by Xbox"),
        ("\\ubisoft game launcher\\games\\", "installed by Ubisoft"),
        ("\\ea games\\", "installed by EA"),
        ("\\itch\\apps\\", "installed by itch.io"),
        ("\\battle.net\\", "installed by Battle.net"),
        ("\\amazon games\\library\\", "installed by Amazon Games"),
        ("\\roblox\\versions\\", "Roblox"),
    ] {
        if p.contains(needle) {
            return Some(what.to_string());
        }
    }
    None
}

/// Looks inside the folder of a shortcut's executable for game-engine fingerprints.
/// Bounded: one directory level, at most 300 entries, never follows links.
pub fn game_install_evidence(exe: &Path) -> Option<String> {
    let dir = exe.parent()?;
    dir.parent()?; // never scan a drive root
    let lower = dir.to_string_lossy().to_lowercase();
    if lower.contains("\\windows\\") || lower.ends_with("\\windows") {
        return None;
    }
    let entries: Vec<(String, bool)> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .take(300)
        .map(|e| (e.file_name().to_string_lossy().to_lowercase(), e.file_type().map(|t| t.is_dir()).unwrap_or(false)))
        .collect();
    let has = |n: &str| entries.iter().any(|(e, _)| e == n);
    // Electron / CEF apps (Discord clients, Spotify, VPN UIs, NVIDIA App...) ship .pak
    // resources and ffmpeg too; they are applications, not games.
    if has("libcef.dll") || has("resources.pak") || has("chrome_100_percent.pak") || has("snapshot_blob.bin") {
        return None;
    }
    let strong = [
        ("unityplayer.dll", "Unity engine"),
        ("gameassembly.dll", "Unity (IL2CPP) engine"),
        ("steam_api64.dll", "Steamworks"),
        ("steam_api.dll", "Steamworks"),
        ("eossdk-win64-shipping.dll", "Epic Online Services"),
        ("galaxy64.dll", "GOG Galaxy SDK"),
        ("data.win", "GameMaker engine"),
        ("nw.pak", "NW.js game"),
        ("fmod.dll", "FMOD game audio"),
        ("fmodstudio.dll", "FMOD game audio"),
        ("bink2w64.dll", "Bink game video"),
        ("physxloader.dll", "PhysX"),
    ];
    for (f, what) in strong {
        if has(f) {
            return Some(format!("{what} found next to the executable"));
        }
    }
    if entries.iter().any(|(e, d)| *d && e.ends_with("_data")) && has("monobleedingedge") {
        return Some("Unity engine".into());
    }
    if entries.iter().any(|(e, d)| !*d && e.ends_with(".pck")) {
        return Some("Godot engine data (.pck)".into());
    }
    if has("engine") && entries.iter().any(|(_, d)| *d) {
        if let Ok(rd) = std::fs::read_dir(dir.join("Engine")) {
            if rd.flatten().take(50).any(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case("Binaries")) {
                return Some("Unreal Engine".into());
            }
        }
    }
    None
}

/// File-category index (0..9, documents..misc_file) of a file name, by extension.
pub fn file_category_index(name: &str) -> usize {
    use crate::organizer::rules::ext_category;
    match ext_category(&crate::util::extension_lower(name).unwrap_or_default()) {
        Some(c) => c.index() - crate::types::Category::NUM_APP,
        None => 8,
    }
}

/// Bounded recursive look inside a folder: up to 3 levels and 2,000 entries.
pub fn folder_profile(p: &Path) -> crate::types::FolderProfile {
    let mut prof = crate::types::FolderProfile::default();
    const MARKERS: &[&str] = &[".git", "cargo.toml", "package.json", "pyproject.toml", "requirements.txt", "go.mod", "pom.xml", "build.gradle", "cmakelists.txt", "makefile", "index.html", ".sln", ".csproj", "composer.json", "gemfile"];
    // breadth-first, so markers one level down are seen before the budget runs out
    let mut stack = std::collections::VecDeque::from([(p.to_path_buf(), 0u32)]);
    let mut seen = 0u32;
    let mut project_dirs: Vec<String> = Vec::new();
    while let Some((dir, depth)) = stack.pop_front() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            seen += 1;
            if seen > 2000 {
                prof.truncated = true;
                return prof;
            }
            let name = e.file_name().to_string_lossy().to_lowercase();
            let Ok(ft) = e.file_type() else { continue };
            let is_marker = MARKERS.iter().any(|m| if m.starts_with('.') && m.len() > 4 && *m != ".git" { name.ends_with(m) } else { name == *m });
            if is_marker && depth <= 1 && !prof.project_markers.contains(&name) {
                prof.project_markers.push(name.clone());
            }
            if is_marker && depth == 1 {
                let parent = dir.to_string_lossy().to_string();
                if !project_dirs.contains(&parent) {
                    project_dirs.push(parent);
                    prof.nested_projects += 1;
                }
            }
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                prof.dirs += 1;
                if depth < 2 && name != "node_modules" && name != ".git" && name != "target" {
                    stack.push_back((e.path(), depth + 1));
                }
            } else {
                prof.files += 1;
                prof.counts[file_category_index(&name)] += 1;
            }
        }
    }
    prof
}

/// Xbox app / Microsoft Store games live in `<drive>:\XboxGames\<Title>`.
pub fn xbox_game_evidence(display_name: &str) -> Option<String> {
    let norm = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let want = norm(display_name);
    if want.len() < 3 {
        return None;
    }
    for d in b'C'..=b'Z' {
        let root = format!("{}:\\XboxGames", d as char);
        let Ok(rd) = std::fs::read_dir(&root) else { continue };
        for e in rd.flatten().take(500) {
            if norm(&e.file_name().to_string_lossy()) == want {
                return Some("installed by the Xbox app".into());
            }
        }
    }
    None
}

pub fn empty_meta() -> ItemMeta {
    ItemMeta::default()
}

pub fn usage_from_table(table: &HashMap<String, Usage>, item: &DesktopItem) -> Option<Usage> {
    let key = |s: &str| s.to_lowercase();
    if let Some(p) = &item.path {
        if let Some(n) = p.file_name() {
            if let Some(u) = table.get(&key(&n.to_string_lossy())) {
                return Some(u.clone());
            }
        }
    }
    if let Some(t) = &item.meta.target {
        if let Some(n) = Path::new(t).file_name() {
            if let Some(u) = table.get(&key(&n.to_string_lossy())) {
                return Some(u.clone());
            }
        }
    }
    None
}

#[cfg(windows)]
pub mod win {
    //! Windows metadata provider (IShellLinkW, version resources, UserAssist, shell icons).
    use super::*;
    use crate::types::Origin;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::Mutex;
    use windows::core::{Interface, PCWSTR};
    use windows::Win32::Foundation::MAX_PATH;
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    };
    use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
    use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ};
    use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
    use windows::Win32::System::Registry::{RegCloseKey, RegEnumKeyExW, RegEnumValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ};
    use windows::Win32::UI::Shell::{IShellLinkW, SHGetFileInfoW, ShellLink, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SLGP_RAWPATH};
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, DrawIconEx, DI_NORMAL};

    const DRIVE_FIXED: u32 = 3;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub struct WinMetadata {
        usage: Mutex<Option<HashMap<String, Usage>>>,
    }

    impl Default for WinMetadata {
        fn default() -> Self {
            WinMetadata { usage: Mutex::new(None) }
        }
    }

    fn expand_env(s: &str) -> String {
        let w = wide(s);
        let mut buf = vec![0u16; 2048];
        let n = unsafe { ExpandEnvironmentStringsW(PCWSTR(w.as_ptr()), Some(&mut buf)) } as usize;
        if n == 0 || n > buf.len() {
            return s.to_string();
        }
        String::from_utf16_lossy(&buf[..n.saturating_sub(1)])
    }

    /// Returns (target, arguments, description). Never resolves (no network, no UI).
    pub fn read_shortcut(path: &Path) -> Option<(Option<String>, Option<String>, Option<String>)> {
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            let pf: IPersistFile = link.cast().ok()?;
            let w: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
            pf.Load(PCWSTR(w.as_ptr()), STGM_READ).ok()?;
            let mut buf = vec![0u16; 2048];
            let _ = link.GetPath(&mut buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32);
            let target = String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(0)]);
            let mut args = vec![0u16; 2048];
            let _ = link.GetArguments(&mut args);
            let args = String::from_utf16_lossy(&args[..args.iter().position(|c| *c == 0).unwrap_or(0)]);
            let mut desc = vec![0u16; 1024];
            let _ = link.GetDescription(&mut desc);
            let desc = String::from_utf16_lossy(&desc[..desc.iter().position(|c| *c == 0).unwrap_or(0)]);
            let nz = |s: String| if s.trim().is_empty() { None } else { Some(s) };
            Some((nz(expand_env(&target)), nz(args), nz(desc)))
        }
    }

    /// Parsing name of an ID-list-only shortcut target (e.g. `shell:AppsFolder\\Pkg!App`).
    pub fn shortcut_idlist_name(path: &Path) -> Option<String> {
        use windows::Win32::UI::Shell::{SHGetNameFromIDList, SIGDN_DESKTOPABSOLUTEPARSING};
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            let pf: IPersistFile = link.cast().ok()?;
            let w: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
            pf.Load(PCWSTR(w.as_ptr()), STGM_READ).ok()?;
            let pidl = link.GetIDList().ok()?;
            let name = SHGetNameFromIDList(pidl, SIGDN_DESKTOPABSOLUTEPARSING).ok();
            windows::Win32::System::Com::CoTaskMemFree(Some(pidl as *const _));
            let n = name?;
            let s = n.to_string().ok();
            windows::Win32::System::Com::CoTaskMemFree(Some(n.0 as *const _));
            s
        }
    }

    /// A shortcut is broken only if its target is on a *fixed local* drive that
    /// exists and the target file does not. Network, removable and virtual
    /// targets are never declared broken.
    pub fn target_is_broken(target: &str) -> bool {
        let t = target.trim();
        let b = t.as_bytes();
        if b.len() < 3 || !b[0].is_ascii_alphabetic() || b[1] != b':' || (b[2] != b'\\' && b[2] != b'/') {
            return false;
        }
        let root = wide(&t[..3]);
        let dt = unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) };
        if dt != DRIVE_FIXED {
            return false;
        }
        Path::new(&t[..3]).exists() && Path::new(t).symlink_metadata().is_err()
    }

    pub fn version_strings(path: &str) -> (Option<String>, Option<String>) {
        unsafe {
            let w = wide(path);
            let size = GetFileVersionInfoSizeW(PCWSTR(w.as_ptr()), None);
            if size == 0 || size > 4 * 1024 * 1024 {
                return (None, None);
            }
            let mut data = vec![0u8; size as usize];
            if GetFileVersionInfoW(PCWSTR(w.as_ptr()), 0, size, data.as_mut_ptr() as *mut _).is_err() {
                return (None, None);
            }
            let mut ptr: *mut core::ffi::c_void = std::ptr::null_mut();
            let mut len = 0u32;
            let tq = wide("\\VarFileInfo\\Translation");
            let mut langs: Vec<(u16, u16)> = vec![(0x0409, 0x04B0), (0x0409, 0x04E4)];
            if VerQueryValueW(data.as_ptr() as *const _, PCWSTR(tq.as_ptr()), &mut ptr, &mut len).as_bool() && len >= 4 {
                let p = ptr as *const u16;
                langs.insert(0, (*p, *p.add(1)));
            }
            let get = |key: &str| -> Option<String> {
                for (l, c) in &langs {
                    let q = wide(&format!("\\StringFileInfo\\{l:04x}{c:04x}\\{key}"));
                    let mut p: *mut core::ffi::c_void = std::ptr::null_mut();
                    let mut n = 0u32;
                    if VerQueryValueW(data.as_ptr() as *const _, PCWSTR(q.as_ptr()), &mut p, &mut n).as_bool() && n > 1 {
                        let s = std::slice::from_raw_parts(p as *const u16, n as usize);
                        let s = String::from_utf16_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())]);
                        if !s.trim().is_empty() {
                            return Some(s.trim().to_string());
                        }
                    }
                }
                None
            };
            (get("CompanyName"), get("FileDescription"))
        }
    }

    /// 8x8 RGBA thumbnail + hue histogram of the item's large shell icon.
    pub fn icon_info(parsing_name: &str) -> Option<IconInfo> {
        unsafe {
            let w = wide(parsing_name);
            let mut fi = SHFILEINFOW::default();
            let r = SHGetFileInfoW(PCWSTR(w.as_ptr()), Default::default(), Some(&mut fi), std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON);
            if r == 0 || fi.hIcon.is_invalid() {
                return None;
            }
            let dc = CreateCompatibleDC(None);
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: 32,
                    biHeight: -32,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok();
            let mut out = None;
            if let Some(bmp) = bmp {
                let old = SelectObject(dc, bmp);
                if DrawIconEx(dc, 0, 0, fi.hIcon, 32, 32, 0, None, DI_NORMAL).is_ok() {
                    let px = std::slice::from_raw_parts(bits as *const u8, 32 * 32 * 4);
                    // BGRA → RGBA; icons without alpha come back with a=0, treat as opaque if any colour
                    let has_alpha = px.chunks_exact(4).any(|p| p[3] != 0);
                    let mut rgba = Vec::with_capacity(32 * 32 * 4);
                    for p in px.chunks_exact(4) {
                        let a = if has_alpha { p[3] } else if p[0] | p[1] | p[2] != 0 { 255 } else { 0 };
                        rgba.extend_from_slice(&[p[2], p[1], p[0], a]);
                    }
                    let mut mini = vec![0u8; 256];
                    for y in 0..8 {
                        for x in 0..8 {
                            let mut acc = [0u32; 4];
                            for yy in 0..4 {
                                for xx in 0..4 {
                                    let i = ((y * 4 + yy) * 32 + x * 4 + xx) * 4;
                                    let a = rgba[i + 3] as u32;
                                    acc[0] += rgba[i] as u32 * a;
                                    acc[1] += rgba[i + 1] as u32 * a;
                                    acc[2] += rgba[i + 2] as u32 * a;
                                    acc[3] += a;
                                }
                            }
                            let o = (y * 8 + x) * 4;
                            if let (Some(r), Some(g), Some(b)) = (acc[0].checked_div(acc[3]), acc[1].checked_div(acc[3]), acc[2].checked_div(acc[3])) {
                                mini[o] = r as u8;
                                mini[o + 1] = g as u8;
                                mini[o + 2] = b as u8;
                            }
                            mini[o + 3] = (acc[3] / 16) as u8;
                        }
                    }
                    let hist = crate::util::hue_histogram(&rgba);
                    out = Some(IconInfo { mini, hist });
                }
                SelectObject(dc, old);
                let _ = DeleteObject(bmp);
            }
            let _ = DeleteDC(dc);
            let _ = DestroyIcon(fi.hIcon);
            out
        }
    }

    fn rot13(s: &str) -> String {
        s.chars()
            .map(|c| match c {
                'a'..='z' => (((c as u8 - b'a' + 13) % 26) + b'a') as char,
                'A'..='Z' => (((c as u8 - b'A' + 13) % 26) + b'A') as char,
                _ => c,
            })
            .collect()
    }

    /// Best-effort run counts from UserAssist (HKCU, read-only). Keyed by lowercase
    /// file name (e.g. `discord.lnk`, `code.exe`). Returns an empty table if
    /// the data is unavailable or tracking is disabled.
    pub fn read_userassist() -> HashMap<String, Usage> {
        let mut table = HashMap::new();
        unsafe {
            let base = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\UserAssist");
            let mut root = HKEY::default();
            if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(base.as_ptr()), 0, KEY_READ, &mut root).is_err() {
                return table;
            }
            let now = crate::util::unix_now();
            let mut i = 0;
            loop {
                let mut name = [0u16; 256];
                let mut nl = name.len() as u32;
                if RegEnumKeyExW(root, i, windows::core::PWSTR(name.as_mut_ptr()), &mut nl, None, windows::core::PWSTR::null(), None, None).is_err() {
                    break;
                }
                i += 1;
                let guid = String::from_utf16_lossy(&name[..nl as usize]);
                let sub = wide(&format!("{guid}\\Count"));
                let mut key = HKEY::default();
                if RegOpenKeyExW(root, PCWSTR(sub.as_ptr()), 0, KEY_READ, &mut key).is_err() {
                    continue;
                }
                let mut j = 0;
                loop {
                    let mut vn = vec![0u16; 1024];
                    let mut vnl = vn.len() as u32;
                    let mut data = vec![0u8; 128];
                    let mut dl = data.len() as u32;
                    let r = RegEnumValueW(key, j, windows::core::PWSTR(vn.as_mut_ptr()), &mut vnl, None, None, Some(data.as_mut_ptr()), Some(&mut dl));
                    if r.is_err() {
                        if r == windows::Win32::Foundation::ERROR_MORE_DATA {
                            j += 1;
                            continue;
                        }
                        break;
                    }
                    j += 1;
                    if dl < 68 {
                        continue;
                    }
                    let decoded = rot13(&String::from_utf16_lossy(&vn[..vnl as usize]));
                    let file = decoded.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase();
                    if file.is_empty() {
                        continue;
                    }
                    let count = u32::from_le_bytes(data[4..8].try_into().unwrap());
                    let ft = u64::from_le_bytes(data[60..68].try_into().unwrap());
                    let days = if ft > 116444736000000000 {
                        let unix = (ft - 116444736000000000) / 10_000_000;
                        Some(((now.saturating_sub(unix)) / 86400) as u32)
                    } else {
                        None
                    };
                    let e = table.entry(file).or_insert(Usage { run_count: Some(0), last_used_days: None });
                    e.run_count = Some(e.run_count.unwrap_or(0).saturating_add(count));
                    e.last_used_days = match (e.last_used_days, days) {
                        (Some(a), Some(b)) => Some(a.min(b)),
                        (a, b) => a.or(b),
                    };
                }
                let _ = RegCloseKey(key);
            }
            let _ = RegCloseKey(root);
        }
        table
    }

    impl MetadataProvider for WinMetadata {
        fn prepare(&self) {
            *self.usage.lock().unwrap() = Some(read_userassist());
        }

        fn fill(&self, item: &mut DesktopItem) {
            basic_meta(item);
            if let Some(path) = item.path.clone() {
                match item.kind {
                    ItemKind::Shortcut => {
                        if let Some((t, a, d)) = read_shortcut(&path) {
                            if let Some(t) = &t {
                                item.meta.broken = target_is_broken(t);
                                if !item.meta.broken {
                                    item.meta.game_evidence = game_url_evidence(t).or_else(|| game_path_evidence(t)).or_else(|| if t.to_lowercase().ends_with(".exe") { game_install_evidence(Path::new(t)) } else { None });
                                }
                                item.meta.exe = Path::new(t).file_name().map(|s| s.to_string_lossy().to_string());
                                if !item.meta.broken && t.to_lowercase().ends_with(".exe") {
                                    let (p, desc) = version_strings(t);
                                    item.meta.publisher = p;
                                    item.meta.description = desc;
                                }
                            }
                            if t.is_none() {
                                // ID-list-only shortcut (Store/Xbox apps): use the shell parsing name.
                                if let Some(pn) = shortcut_idlist_name(&path) {
                                    item.meta.exe = pn.rsplit(['\\', '!']).next().map(String::from);
                                    item.meta.target = Some(pn);
                                }
                                item.meta.game_evidence = xbox_game_evidence(&item.display_name);
                            }
                            if t.is_some() {
                                item.meta.target = t;
                            }
                            item.meta.arguments = a;
                            if item.meta.description.is_none() {
                                item.meta.description = d;
                            }
                        }
                    }
                    ItemKind::Executable => {
                        let (p, d) = version_strings(&path.to_string_lossy());
                        item.meta.publisher = p;
                        item.meta.description = d;
                    }
                    _ => {}
                }
            }
            if let Some(table) = self.usage.lock().unwrap().as_ref() {
                item.meta.usage = usage_from_table(table, item);
            }
            item.meta.icon = icon_info(&item.parsing_name).or_else(|| Some(synthetic_icon(&item.display_name)));
            let _ = (MAX_PATH, Origin::User);
        }
    }
}

#[cfg(test)]
mod evidence_tests {
    use super::*;

    #[test]
    fn launcher_urls_and_install_paths() {
        assert!(game_url_evidence("steam://rungameid/730").is_some());
        assert!(game_url_evidence("com.epicgames.launcher://apps/Fortnite?action=launch").is_some());
        assert!(game_url_evidence("https://store.steampowered.com").is_none());
        assert!(game_path_evidence(r"D:\SteamLibrary\steamapps\common\Celeste\Celeste.exe").is_some());
        assert!(game_path_evidence(r"C:\Program Files\Epic Games\Fortnite\x.exe").is_some());
        assert!(game_path_evidence(r"C:\Program Files\Mozilla Firefox\firefox.exe").is_none());
    }

    #[test]
    fn engine_fingerprints_but_not_electron() {
        let t = crate::util::TempDir::new("fomd-ev").unwrap();
        let game = t.path().join("Some Game");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("Game.exe"), b"x").unwrap();
        std::fs::write(game.join("UnityPlayer.dll"), b"x").unwrap();
        assert!(game_install_evidence(&game.join("Game.exe")).is_some());
        let app = t.path().join("Chat");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join("Chat.exe"), b"x").unwrap();
        std::fs::write(app.join("resources.pak"), b"x").unwrap();
        std::fs::write(app.join("ffmpeg.dll"), b"x").unwrap();
        assert!(game_install_evidence(&app.join("Chat.exe")).is_none());
    }

    #[test]
    fn folder_profile_reads_contents() {
        let t = crate::util::TempDir::new("fomd-fp").unwrap();
        let photos = t.path().join("Trip");
        std::fs::create_dir_all(photos.join("day2")).unwrap();
        for i in 0..5 {
            std::fs::write(photos.join(format!("IMG_{i}.jpg")), b"x").unwrap();
        }
        std::fs::write(photos.join("day2").join("IMG_9.png"), b"x").unwrap();
        let p = folder_profile(&photos);
        assert_eq!(p.files, 6);
        assert!(p.project_markers.is_empty());
        let proj = t.path().join("site");
        std::fs::create_dir_all(proj.join("app")).unwrap();
        std::fs::write(proj.join("app").join("package.json"), b"{}").unwrap();
        assert!(!folder_profile(&proj).project_markers.is_empty(), "markers one level down count");
    }
}
