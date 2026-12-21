//! Turns classifications into a concrete plan: which files move where, what
//! gets staged, how icons are grouped. Pure function of its inputs.

use crate::layout::{Group, LayoutItem};
use crate::organizer::{group_for, Classification};
use crate::review::Visual;
use crate::scanner::Snapshot;
use crate::types::{Category, DesktopItem, Grouping, IconInfo, ItemKind, Mode, Placement, Point};
use crate::util::unique_path;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageReason {
    BrokenShortcut,
    DuplicateShortcut { of: String },
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PlanSummary {
    pub files_to_move: usize,
    pub folders_to_create: Vec<String>,
    pub folders_reused: Vec<String>,
    pub broken_shortcuts: Vec<String>,
    pub duplicate_shortcuts: Vec<String>,
    pub grouped_icons: usize,
    pub groups: Vec<String>,
    pub left_alone: usize,
    pub low_confidence: usize,
    pub skipped: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub create_dirs: Vec<PathBuf>,
    /// (item id, destination path)
    pub moves: Vec<(usize, PathBuf)>,
    pub stages: Vec<(usize, StageReason)>,
    pub pinned: Vec<LayoutItem>,
    pub groups: Vec<Group>,
    /// Items left where they are.
    pub fixed: Vec<(String, Point)>,
    pub visuals: HashMap<String, Visual>,
    pub usage_reliable: bool,
    pub summary: PlanSummary,
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.moves.is_empty() && self.stages.is_empty() && self.pinned.is_empty() && self.groups.iter().all(|g| g.items.is_empty())
    }
    pub fn arranged_keys(&self) -> Vec<String> {
        self.pinned.iter().map(|i| i.key.clone()).chain(self.groups.iter().flat_map(|g| g.items.iter().map(|i| i.key.clone()))).collect()
    }
}

pub struct PlanInput<'a> {
    pub snapshot: &'a Snapshot,
    pub classes: &'a [Classification],
    pub mode: Mode,
    pub grouping: Grouping,
    pub desktop_dir: &'a Path,
    pub exists: &'a dyn Fn(&Path) -> bool,
    pub is_dir: &'a dyn Fn(&Path) -> bool,
    /// Unix time now, and per-item modification times, to skip files still being written.
    pub now: u64,
    pub modified: &'a dyn Fn(&Path) -> Option<u64>,
}

const TEMP_EXT: &[&str] = &["crdownload", "part", "partial", "download", "tmp", "opdownload", "!ut"];

fn descriptive_folder_name(cat: Category, members: &[&DesktopItem]) -> String {
    let frac = |pred: &dyn Fn(&DesktopItem) -> bool| members.iter().filter(|m| pred(m)).count() as f32 / members.len().max(1) as f32;
    let ext_in = |exts: &'static [&'static str]| move |m: &DesktopItem| m.meta.extension.as_deref().map(|e| exts.contains(&e)).unwrap_or(false);
    match cat {
        Category::Images if frac(&|m| {
            let n = m.display_name.to_lowercase();
            n.contains("screenshot") || n.contains("screen shot") || n.contains("capture") || n.starts_with("snip")
        }) >= 0.6 => "Screenshots".into(),
        Category::Documents if frac(&ext_in(&["pdf"])) >= 0.99 => "PDFs".into(),
        Category::Documents if frac(&ext_in(&["xls", "xlsx", "csv", "ods"])) >= 0.99 => "Spreadsheets".into(),
        Category::Documents if frac(&ext_in(&["ppt", "pptx", "odp", "key"])) >= 0.99 => "Presentations".into(),
        c => c.title().to_string(),
    }
}

fn label_chars(name: &str) -> usize {
    name.chars().count().clamp(1, 40)
}

fn usage_score(it: &DesktopItem) -> f32 {
    it.meta.usage.as_ref().and_then(|u| u.run_count).map(|r| ((r as f32) + 1.0).ln()).unwrap_or(0.0)
}

fn layout_item(it: &DesktopItem) -> LayoutItem {
    LayoutItem {
        key: it.parsing_name.clone(),
        name: it.display_name.clone(),
        hue_bin: it.meta.icon.as_ref().map(|i| i.dominant_bin()).unwrap_or(8),
        usage: usage_score(it),
    }
}

fn group_priority(key: &str) -> i32 {
    if key == "cat:system" {
        return 1;
    }
    if key == "folders" {
        return 60;
    }
    if key.ends_with("misc_app") || key.ends_with("misc_file") {
        return 100;
    }
    if let Some(c) = key.strip_prefix("cat:").and_then(Category::parse) {
        return 10 + c.index() as i32;
    }
    if let Some(t) = key.strip_prefix("use:") {
        return match t {
            "Daily drivers" => 2,
            "Regulars" => 3,
            "Occasional" => 4,
            _ => 5,
        };
    }
    20
}

fn normalized_target(it: &DesktopItem) -> Option<String> {
    let t = it.meta.target.as_ref()?.trim().to_lowercase();
    if t.is_empty() {
        return None;
    }
    Some(format!("{}|{}", t, it.meta.arguments.as_deref().unwrap_or("").trim().to_lowercase()))
}

/// Shortcut copies such as "Discord (2)" or "Discord - Copy" that point at the same target.
fn find_duplicates(items: &[DesktopItem]) -> Vec<(usize, String)> {
    let mut by_target: BTreeMap<String, Vec<&DesktopItem>> = BTreeMap::new();
    for it in items.iter().filter(|i| i.kind == ItemKind::Shortcut && i.movable() && !i.meta.broken) {
        if let Some(t) = normalized_target(it) {
            by_target.entry(t).or_default().push(it);
        }
    }
    let mut out = Vec::new();
    for (_, mut v) in by_target {
        if v.len() < 2 {
            continue;
        }
        let suffixy = |n: &str| {
            let l = n.to_lowercase();
            l.ends_with(')') || l.contains(" - copy") || l.contains(" - shortcut") || l.ends_with(" copy")
        };
        v.sort_by_key(|i| (suffixy(&i.display_name), i.display_name.chars().count(), i.display_name.to_lowercase()));
        let keep = v[0].display_name.clone();
        for d in &v[1..] {
            out.push((d.id, keep.clone()));
        }
    }
    out
}

pub fn build(input: &PlanInput) -> Plan {
    let snap = input.snapshot;
    let mut plan = Plan::default();
    let with_usage = snap.items.iter().filter(|i| i.kind.is_app() && i.meta.usage.as_ref().and_then(|u| u.run_count).is_some()).count();
    let apps = snap.items.iter().filter(|i| i.kind.is_app()).count().max(1);
    plan.usage_reliable = with_usage * 2 >= apps;

    for it in &snap.items {
        let label = label_chars(&it.display_name);
        let (hue, mini) = match &it.meta.icon {
            Some(i) => (i.dominant_bin(), i.mini.clone()),
            None => (8, vec![160u8; 256]),
        };
        plan.visuals.insert(it.parsing_name.clone(), Visual { hue_bin: hue, label_chars: label, mini });
    }

    let mut staged: HashMap<usize, StageReason> = HashMap::new();
    if input.mode == Mode::Feao {
        for it in snap.items.iter().filter(|i| i.kind == ItemKind::Shortcut && i.meta.broken && i.movable()) {
            staged.insert(it.id, StageReason::BrokenShortcut);
            plan.summary.broken_shortcuts.push(it.display_name.clone());
        }
        for (id, of) in find_duplicates(&snap.items) {
            if let std::collections::hash_map::Entry::Vacant(e) = staged.entry(id) {
                plan.summary.duplicate_shortcuts.push(snap.items[id].display_name.clone());
                e.insert(StageReason::DuplicateShortcut { of });
            }
        }
    }

    // ---- files into folders
    let moves_files = matches!(input.mode, Mode::Folders | Mode::Feao);
    let mut by_cat: BTreeMap<Category, Vec<&DesktopItem>> = BTreeMap::new();
    let mut existing_folder_items: Vec<&DesktopItem> = Vec::new();
    for it in &snap.items {
        if staged.contains_key(&it.id) {
            continue;
        }
        let c = &input.classes[it.id];
        if c.source != crate::organizer::ClassSource::Model && c.conservative {
            plan.summary.low_confidence += 1;
        }
        if !moves_files || it.kind.is_app() {
            continue;
        }
        if !it.movable() {
            if it.kind == ItemKind::Folder {
                existing_folder_items.push(it);
            }
            continue;
        }
        let path = it.path.as_ref().unwrap();
        if it.kind == ItemKind::File {
            if let Some(e) = &it.meta.extension {
                if TEMP_EXT.contains(&e.as_str()) {
                    plan.summary.skipped.push((it.display_name.clone(), "still downloading".into()));
                    continue;
                }
            }
            if let Some(m) = (input.modified)(path) {
                if input.now.saturating_sub(m) < 60 {
                    plan.summary.skipped.push((it.display_name.clone(), "modified in the last minute".into()));
                    continue;
                }
            }
        }
        let file_away = match it.kind {
            ItemKind::File => {
                c.placement != Placement::Pin && (!c.conservative || (input.mode == Mode::Feao && c.category == Category::MiscFile))
            }
            ItemKind::Folder => c.category == Category::CodeProject && !c.conservative,
            _ => false,
        };
        if file_away {
            by_cat.entry(c.category).or_default().push(it);
        } else if it.kind == ItemKind::Folder {
            existing_folder_items.push(it);
        }
    }
    // Folders mode skips misc files with a single item (not worth a folder).
    if input.mode == Mode::Folders {
        if let Some(v) = by_cat.get(&Category::MiscFile) {
            if v.len() < 2 {
                by_cat.remove(&Category::MiscFile);
            }
        }
    }
    let mut new_folder_keys: Vec<(String, String)> = Vec::new();
    let mut moved_ids: Vec<usize> = Vec::new();
    for (cat, members) in &by_cat {
        if members.is_empty() {
            continue;
        }
        let name = descriptive_folder_name(*cat, members);
        let candidate = input.desktop_dir.join(&name);
        // Reuse an existing plain folder of that name; never merge into a link/junction or a file.
        let reuse = (input.exists)(&candidate) && (input.is_dir)(&candidate) && !snap.items.iter().any(|i| i.path.as_deref() == Some(candidate.as_path()) && (i.reparse_point || i.hidden));
        let dir = if reuse {
            plan.summary.folders_reused.push(name.clone());
            candidate
        } else {
            let d = unique_path(input.desktop_dir, &name, true, input.exists);
            plan.create_dirs.push(d.clone());
            plan.summary.folders_to_create.push(d.file_name().unwrap().to_string_lossy().to_string());
            let key = d.to_string_lossy().to_string();
            new_folder_keys.push((key, d.file_name().unwrap().to_string_lossy().to_string()));
            d
        };
        let mut claimed: Vec<PathBuf> = Vec::new();
        for m in members {
            let src = m.path.clone().unwrap();
            if src == dir {
                continue; // never move a folder into itself
            }
            let fname = src.file_name().unwrap().to_string_lossy().to_string();
            let exists_or_claimed = |p: &Path| (input.exists)(p) || claimed.iter().any(|c| c == p);
            let dst = unique_path(&dir, &fname, m.kind == ItemKind::Folder, &exists_or_claimed);
            claimed.push(dst.clone());
            plan.moves.push((m.id, dst));
            moved_ids.push(m.id);
        }
    }
    plan.summary.files_to_move = plan.moves.len();
    for (id, reason) in staged {
        plan.stages.push((id, reason));
    }
    plan.stages.sort_by_key(|s| s.0);

    // ---- icon groups
    let arrange_apps = matches!(input.mode, Mode::Shortcuts | Mode::Feao);
    let arrange_folders = matches!(input.mode, Mode::Folders | Mode::Feao);
    let mut groups: BTreeMap<String, Group> = BTreeMap::new();
    let gone: Vec<usize> = moved_ids.iter().copied().chain(plan.stages.iter().map(|s| s.0)).collect();
    for it in &snap.items {
        if gone.contains(&it.id) {
            continue;
        }
        let c = &input.classes[it.id];
        let pos = it.position.unwrap_or_default();
        if arrange_apps && it.kind.is_app() {
            if c.placement == Placement::Pin {
                plan.pinned.push(layout_item(it));
            } else {
                let (key, title) = group_for(it, c, input.grouping, plan.usage_reliable);
                groups.entry(key.clone()).or_insert_with(|| Group { priority: group_priority(&key), key, title, items: vec![] }).items.push(layout_item(it));
            }
        } else if arrange_folders && it.kind == ItemKind::Folder && existing_folder_items.iter().any(|f| f.id == it.id) {
            groups.entry("folders".into()).or_insert_with(|| Group { key: "folders".into(), title: "Folders".into(), items: vec![], priority: 60 }).items.push(layout_item(it));
        } else {
            plan.fixed.push((it.parsing_name.clone(), pos));
            plan.summary.left_alone += 1;
        }
    }
    if arrange_folders {
        let folder_icon = IconInfo::folder_placeholder();
        for (key, name) in &new_folder_keys {
            plan.visuals.insert(key.clone(), Visual { hue_bin: folder_icon.dominant_bin(), label_chars: label_chars(name), mini: folder_icon.mini.clone() });
            groups.entry("folders".into()).or_insert_with(|| Group { key: "folders".into(), title: "Folders".into(), items: vec![], priority: 60 }).items.push(LayoutItem {
                key: key.clone(),
                name: name.clone(),
                hue_bin: 1,
                usage: 0.0,
            });
        }
    }
    plan.pinned.sort_by_key(|a| a.name.to_lowercase());
    plan.groups = groups.into_values().filter(|g| !g.items.is_empty()).collect();
    plan.summary.grouped_icons = plan.pinned.len() + plan.groups.iter().map(|g| g.items.len()).sum::<usize>();
    plan.summary.groups = plan.groups.iter().map(|g| format!("{} ({})", g.title, g.items.len())).collect();
    plan
}
