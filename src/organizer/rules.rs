//! RULE-BASED FALLBACK classifier.
//!
//! Used (a) when the Organizer model is missing from the build and (b) for any
//! item the model classifies below its confidence threshold. Deliberately
//! conservative: it only commits to a category when a strong signal exists.

use super::features::{tokens, ItemRecord};
use crate::types::{Category, ItemKind};

/// Returns (category, confidence) or None when no rule is confident.
pub fn classify(r: &ItemRecord) -> Option<(Category, f32)> {
    let kind = r.kind_enum();
    if kind.is_app() {
        classify_app(r)
    } else {
        classify_file(r, kind)
    }
}

const APP_KEYWORDS: &[(&str, Category)] = &[
    // system
    ("recycle", Category::System), ("this pc", Category::System), ("computer", Category::System),
    ("control panel", Category::System), ("task manager", Category::System), ("device manager", Category::System),
    ("regedit", Category::System), ("registry editor", Category::System), ("command prompt", Category::System),
    ("network", Category::System), ("user files", Category::System),
    // browsers
    ("chrome", Category::Browsers), ("firefox", Category::Browsers), ("microsoft edge", Category::Browsers),
    ("opera", Category::Browsers), ("brave", Category::Browsers), ("vivaldi", Category::Browsers),
    ("tor browser", Category::Browsers), ("chromium", Category::Browsers), ("waterfox", Category::Browsers),
    ("librewolf", Category::Browsers), ("arc", Category::Browsers),
    // communication
    ("discord", Category::Communication), ("slack", Category::Communication), ("teams", Category::Communication),
    ("zoom", Category::Communication), ("skype", Category::Communication), ("whatsapp", Category::Communication),
    ("telegram", Category::Communication), ("signal", Category::Communication), ("thunderbird", Category::Communication),
    ("outlook", Category::Communication), ("messenger", Category::Communication), ("element", Category::Communication),
    // games
    ("steam", Category::Games), ("epic games", Category::Games), ("riot client", Category::Games),
    ("valorant", Category::Games), ("league of legends", Category::Games), ("minecraft", Category::Games),
    ("roblox", Category::Games), ("battle.net", Category::Games), ("gog galaxy", Category::Games),
    ("ubisoft", Category::Games), ("ea app", Category::Games), ("xbox", Category::Games), ("fortnite", Category::Games),
    ("counter-strike", Category::Games), ("dota", Category::Games), ("genshin", Category::Games),
    ("retroarch", Category::Games), ("dolphin", Category::Games), ("itch", Category::Games), ("osu", Category::Games),
    // development
    ("visual studio", Category::Development), ("vs code", Category::Development), ("vscode", Category::Development),
    ("pycharm", Category::Development), ("intellij", Category::Development), ("webstorm", Category::Development),
    ("rider", Category::Development), ("clion", Category::Development), ("android studio", Category::Development),
    ("git", Category::Development), ("github desktop", Category::Development), ("terminal", Category::Development),
    ("powershell", Category::Development), ("docker", Category::Development), ("postman", Category::Development),
    ("sublime text", Category::Development), ("cursor", Category::Development), ("unity hub", Category::Development),
    ("godot", Category::Development), ("dbeaver", Category::Development), ("wsl", Category::Development),
    ("node.js", Category::Development), ("python", Category::Development), ("eclipse", Category::Development),
    // creative
    ("photoshop", Category::Creative), ("illustrator", Category::Creative), ("premiere", Category::Creative),
    ("after effects", Category::Creative), ("lightroom", Category::Creative), ("blender", Category::Creative),
    ("gimp", Category::Creative), ("krita", Category::Creative), ("figma", Category::Creative),
    ("davinci resolve", Category::Creative), ("obs studio", Category::Creative), ("audacity", Category::Creative),
    ("fl studio", Category::Creative), ("ableton", Category::Creative), ("inkscape", Category::Creative),
    ("affinity", Category::Creative), ("paint.net", Category::Creative), ("clip studio", Category::Creative),
    ("capcut", Category::Creative), ("reaper", Category::Creative),
    // productivity
    ("word", Category::Productivity), ("excel", Category::Productivity), ("powerpoint", Category::Productivity),
    ("onenote", Category::Productivity), ("notion", Category::Productivity), ("obsidian", Category::Productivity),
    ("acrobat", Category::Productivity), ("libreoffice", Category::Productivity), ("todoist", Category::Productivity),
    ("evernote", Category::Productivity), ("trello", Category::Productivity), ("calendar", Category::Productivity),
    // media
    ("spotify", Category::Media), ("vlc", Category::Media), ("itunes", Category::Media), ("netflix", Category::Media),
    ("plex", Category::Media), ("foobar2000", Category::Media), ("winamp", Category::Media), ("mpc-hc", Category::Media),
    ("media player", Category::Media), ("youtube", Category::Media), ("twitch", Category::Media), ("kodi", Category::Media),
    ("musicbee", Category::Media), ("potplayer", Category::Media),
    // utilities
    ("7-zip", Category::Utilities), ("winrar", Category::Utilities), ("everything", Category::Utilities),
    ("powertoys", Category::Utilities), ("ccleaner", Category::Utilities), ("vpn", Category::Utilities),
    ("bitwarden", Category::Utilities), ("keepass", Category::Utilities), ("1password", Category::Utilities),
    ("notepad++", Category::Utilities), ("teamviewer", Category::Utilities), ("anydesk", Category::Utilities),
    ("qbittorrent", Category::Utilities), ("sharex", Category::Utilities), ("greenshot", Category::Utilities),
    ("malwarebytes", Category::Utilities), ("cpu-z", Category::Utilities), ("hwmonitor", Category::Utilities),
    ("msi afterburner", Category::Utilities), ("rufus", Category::Utilities), ("treesize", Category::Utilities),
    ("onedrive", Category::Utilities), ("dropbox", Category::Utilities), ("google drive", Category::Utilities),
];

const PUBLISHERS: &[(&str, Category)] = &[
    ("valve", Category::Games), ("riot games", Category::Games), ("epic games", Category::Games),
    ("blizzard", Category::Games), ("mojang", Category::Games), ("ubisoft", Category::Games),
    ("electronic arts", Category::Games), ("cd projekt", Category::Games), ("rockstar", Category::Games),
    ("jetbrains", Category::Development), ("github", Category::Development), ("docker", Category::Development),
    ("adobe", Category::Creative), ("blender foundation", Category::Creative), ("serif", Category::Creative),
    ("mozilla", Category::Browsers), ("google llc", Category::Browsers), ("opera", Category::Browsers),
    ("discord", Category::Communication), ("slack", Category::Communication), ("zoom", Category::Communication),
    ("spotify", Category::Media), ("videolan", Category::Media),
    ("igor pavlov", Category::Utilities), ("win.rar", Category::Utilities), ("voidtools", Category::Utilities),
];

fn haystack(r: &ItemRecord) -> String {
    let mut s = String::new();
    for part in [Some(&r.name), r.exe.as_ref(), r.description.as_ref()].into_iter().flatten() {
        s.push(' ');
        s.push_str(&part.to_lowercase());
    }
    if let Some(t) = &r.target {
        if let Some(last) = t.rsplit(['\\', '/']).find(|p| !p.is_empty()) {
            s.push(' ');
            s.push_str(&last.to_lowercase());
        }
    }
    s.push(' ');
    s
}

fn contains_word(hay: &str, needle: &str) -> bool {
    let mut start = 0;
    while let Some(i) = hay[start..].find(needle) {
        let a = start + i;
        let b = a + needle.len();
        let before_ok = a == 0 || !hay[..a].chars().last().unwrap().is_alphanumeric();
        let after_ok = b >= hay.len() || !hay[b..].chars().next().unwrap().is_alphanumeric();
        if before_ok && after_ok {
            return true;
        }
        start = a + needle.len().max(1);
        if start >= hay.len() {
            break;
        }
    }
    false
}

fn classify_app(r: &ItemRecord) -> Option<(Category, f32)> {
    if r.kind_enum() == ItemKind::Virtual {
        return Some((Category::System, 0.95));
    }
    let hay = haystack(r);
    for (kw, cat) in APP_KEYWORDS {
        if contains_word(&hay, kw) {
            return Some((*cat, 0.85));
        }
    }
    if let Some(p) = &r.publisher {
        let p = p.to_lowercase();
        for (kw, cat) in PUBLISHERS {
            if p.contains(kw) {
                return Some((*cat, 0.7));
            }
        }
    }
    if r.kind_enum() == ItemKind::Url {
        if let Some(t) = &r.target {
            let t = t.to_lowercase();
            if t.starts_with("steam://") || t.starts_with("com.epicgames") {
                return Some((Category::Games, 0.9));
            }
        }
    }
    None
}

const DOC_EXT: &[&str] = &[
    "pdf", "doc", "docx", "odt", "rtf", "txt", "md", "xls", "xlsx", "ods", "csv", "ppt", "pptx", "odp", "epub",
    "pages", "key", "numbers", "xps", "one", "tex",
];
const IMG_EXT: &[&str] =
    &["png", "jpg", "jpeg", "gif", "bmp", "webp", "heic", "heif", "tif", "tiff", "svg", "ico", "avif", "raw", "cr2", "nef", "dng", "psd", "xcf", "kra"];
const VID_EXT: &[&str] = &["mp4", "mkv", "mov", "avi", "wmv", "webm", "m4v", "flv", "mpg", "mpeg", "3gp", "ts"];
const AUD_EXT: &[&str] = &["mp3", "wav", "flac", "aac", "ogg", "m4a", "wma", "opus", "mid", "midi", "aiff", "alac"];
const ARC_EXT: &[&str] = &["zip", "rar", "7z", "tar", "gz", "tgz", "bz2", "xz", "iso", "cab", "zst", "img"];
const INST_EXT: &[&str] = &["msi", "msix", "msixbundle", "appx", "appxbundle"];
const CODE_EXT: &[&str] = &[
    "py", "js", "ts", "rs", "c", "cpp", "h", "hpp", "cs", "java", "go", "rb", "php", "html", "css", "json", "xml",
    "yml", "yaml", "toml", "sh", "ps1", "bat", "cmd", "ipynb", "sql", "lua", "kt", "swift",
];
const SCHOOL_WORDS: &[&str] = &[
    "hw", "homework", "assignment", "essay", "lab", "lecture", "syllabus", "exam", "quiz", "midterm", "thesis",
    "worksheet", "coursework", "semester", "chapter", "notes", "study", "studyguide", "class", "course", "tutorial",
    "dissertation", "bio", "chem", "calc", "physics", "history", "english", "math",
];
const PROJECT_MARKERS: &[&str] = &[
    ".git", "cargo.toml", "package.json", "pyproject.toml", "requirements.txt", "go.mod", "pom.xml",
    "build.gradle", "makefile", "cmakelists.txt", ".sln", ".csproj", "src", "readme.md", ".vscode", "node_modules",
];

fn looks_like_course_code(name: &str) -> bool {
    // e.g. "CS 101", "BIO101", "MATH-221"
    let b = name.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let s = i;
        while i < b.len() && b[i].is_ascii_alphabetic() {
            i += 1;
        }
        let letters = i - s;
        let mut j = i;
        while j < b.len() && (b[j] == b' ' || b[j] == b'-' || b[j] == b'_') {
            j += 1;
        }
        let ds = j;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        let digits = j - ds;
        if (2..=4).contains(&letters) && digits == 3 && b[s..s + letters].iter().all(|c| c.is_ascii_uppercase()) {
            return true;
        }
        i = if i == s { i + 1 } else { i };
    }
    false
}

pub fn is_project_folder(context: &[String]) -> bool {
    let hits = context
        .iter()
        .filter(|c| {
            let c = c.to_lowercase();
            PROJECT_MARKERS.iter().any(|m| if m.starts_with('.') && m.len() > 4 { c.ends_with(m) || c == *m } else { c == *m })
        })
        .count();
    hits >= 2 || context.iter().any(|c| c.eq_ignore_ascii_case(".git"))
}

/// Category of a file purely from its extension (None = unknown / ambiguous).
pub fn ext_category(e: &str) -> Option<Category> {
    if DOC_EXT.contains(&e) {
        Some(Category::Documents)
    } else if IMG_EXT.contains(&e) {
        Some(Category::Images)
    } else if VID_EXT.contains(&e) {
        Some(Category::Videos)
    } else if AUD_EXT.contains(&e) {
        Some(Category::Audio)
    } else if ARC_EXT.contains(&e) {
        Some(Category::Archives)
    } else if INST_EXT.contains(&e) {
        Some(Category::Installers)
    } else if CODE_EXT.contains(&e) {
        Some(Category::CodeProject)
    } else {
        None
    }
}

/// Game launchers, mod launchers and game tools that the generic model tends to miss.
const GAME_TOOLS: &[&str] = &[
    "fishstrap", "bloxstrap", "roblox", "lunar client", "badlion", "feather client", "prism launcher", "multimc",
    "tlauncher", "curseforge", "modrinth", "overwolf", "medal", "steamtools", "steam tools", "playnite",
    "heroic", "gog galaxy", "ea app", "battle.net", "ubisoft connect", "xbox", "r2modman", "vortex",
    "minecraft", "osu", "retroarch", "dolphin", "yuzu", "ryujinx", "pcsx2", "rpcs3", "cemu",
];
const HARDWARE_TOOLS: &[&str] = &[
    "nvidia", "geforce", "amd software", "adrenalin", "radeon", "intel graphics", "logitech", "razer",
    "corsair", "icue", "steelseries", "msi center", "armoury crate", "afterburner", "hwinfo", "cpu-z", "gpu-z",
];

/// Evidence strong enough to overrule the model (install location, engine files,
/// launcher URL, well-known launcher names). Returns category, confidence and a reason.
pub fn strong(it: &crate::types::DesktopItem) -> Option<(Category, f32, String)> {
    if it.kind.is_app() {
        let hay = format!(" {} {} ", it.display_name.to_lowercase(), it.meta.exe.as_deref().unwrap_or("").to_lowercase());
        for k in HARDWARE_TOOLS {
            if contains_word(&hay, k) {
                return Some((Category::Utilities, 0.9, format!("hardware/driver tool `{k}`")));
            }
        }
        if let Some(e) = &it.meta.game_evidence {
            // A launcher URL is softer evidence: Steam also sells software (e.g. Blender).
            let conf = if e.starts_with("launched by") { 0.8 } else { 0.98 };
            return Some((Category::Games, conf, e.clone()));
        }
        for k in GAME_TOOLS {
            if contains_word(&hay, k) {
                return Some((Category::Games, 0.9, format!("game launcher/tool `{k}`")));
            }
        }
    }
    if it.kind == ItemKind::Folder {
        let p = it.meta.folder_profile.as_ref()?;
        if p.nested_projects >= 2 {
            return Some((Category::CodeProject, 0.9, format!("a folder of {} projects", p.nested_projects)));
        }
        if !p.project_markers.is_empty() {
            return Some((Category::CodeProject, 0.95, format!("project files: {}", p.project_markers.join(", "))));
        }
        if p.files >= 3 {
            let (best, n) = p.counts.iter().enumerate().take(8).max_by_key(|(_, c)| **c).map(|(i, c)| (i, *c)).unwrap();
            if n as f32 / p.files as f32 >= 0.6 {
                let cat = Category::from_index(Category::NUM_APP + best);
                return Some((cat, 0.85, format!("{n} of {} files are {}", p.files, cat.as_str())));
            }
        }
        if p.files < 3 && p.dirs == 0 {
            return None; // (nearly) empty: the name is all there is, let the model judge it
        }
        // a folder of mixed stuff stays a plain folder
        return Some((Category::MiscFile, 0.8, format!("mixed contents ({} files)", p.files)));
    }
    None
}

fn classify_file(r: &ItemRecord, kind: ItemKind) -> Option<(Category, f32)> {
    if kind == ItemKind::Folder {
        if is_project_folder(&r.folder_context) {
            return Some((Category::CodeProject, 0.9));
        }
        return None;
    }
    let ext = r.extension.clone().unwrap_or_default();
    let toks = tokens(crate::util::file_stem(&r.name));
    let school = toks.iter().any(|t| SCHOOL_WORDS.contains(&t.as_str())) || looks_like_course_code(&r.name);
    let e = ext.as_str();
    if DOC_EXT.contains(&e) {
        return Some(if school { (Category::School, 0.75) } else { (Category::Documents, 0.85) });
    }
    if IMG_EXT.contains(&e) {
        return Some((Category::Images, 0.9));
    }
    if VID_EXT.contains(&e) {
        return Some((Category::Videos, 0.9));
    }
    if AUD_EXT.contains(&e) {
        return Some((Category::Audio, 0.9));
    }
    if ARC_EXT.contains(&e) {
        return Some((Category::Archives, 0.9));
    }
    if INST_EXT.contains(&e) {
        return Some((Category::Installers, 0.95));
    }
    if e == "exe" {
        let n = r.name.to_lowercase();
        if ["setup", "install", "installer", "update", "x64", "win64", "amd64"].iter().any(|k| n.contains(k)) {
            return Some((Category::Installers, 0.85));
        }
        return None; // portable app? leave it alone.
    }
    if CODE_EXT.contains(&e) {
        return Some((Category::CodeProject, 0.6));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rec(kind: &str, name: &str, ext: Option<&str>) -> ItemRecord {
        ItemRecord { kind: kind.into(), name: name.into(), extension: ext.map(String::from), ..Default::default() }
    }
    #[test]
    fn rules_work() {
        assert_eq!(classify(&rec("shortcut", "Discord", None)).unwrap().0, Category::Communication);
        assert_eq!(classify(&rec("shortcut", "Google Chrome", None)).unwrap().0, Category::Browsers);
        assert_eq!(classify(&rec("file", "BIO 101 lab report.docx", Some("docx"))).unwrap().0, Category::School);
        assert_eq!(classify(&rec("file", "ChromeSetup.exe", Some("exe"))).unwrap().0, Category::Installers);
        assert!(classify(&rec("shortcut", "Zxqwv Frobnicator", None)).is_none());
        assert!(looks_like_course_code("CS 101 notes"));
        assert!(!looks_like_course_code("IMG 2041"));
    }
}
