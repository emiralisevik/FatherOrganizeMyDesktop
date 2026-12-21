//! Feature extraction for the Organizer. This file and
//! `training/common/fomd_features.py` MUST stay in lockstep; the shared test
//! vectors in `training/common/feature_vectors.json` check that they do.

use crate::types::{DesktopItem, ItemKind, Usage};
use crate::util::{file_stem, fnv1a32};
use serde::{Deserialize, Serialize};

pub const DENSE_DIM: usize = 22;
pub const MAX_FEATURES: usize = 256;

/// One item exactly as described by `training/organizer/SCHEMA.md`.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct ItemRecord {
    pub kind: String,
    pub name: String,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub exe: Option<String>,
    #[serde(default)]
    pub extension: Option<String>,
    #[serde(default)]
    pub publisher: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub folder_context: Vec<String>,
    #[serde(default)]
    pub usage: Option<Usage>,
    #[serde(default)]
    pub icon_colors: Option<Vec<f32>>,
    #[serde(default)]
    pub size_bytes: Option<u64>,
}

impl ItemRecord {
    pub fn from_item(it: &DesktopItem) -> ItemRecord {
        ItemRecord {
            kind: it.kind.as_str().to_string(),
            name: it.display_name.clone(),
            target: it.meta.target.clone(),
            exe: it.meta.exe.clone(),
            extension: it.meta.extension.clone(),
            publisher: it.meta.publisher.clone(),
            description: it.meta.description.clone(),
            folder_context: it.meta.folder_context.iter().take(12).cloned().collect(),
            usage: it.meta.usage.clone(),
            icon_colors: it.meta.icon.as_ref().map(|i| i.hist.to_vec()),
            size_bytes: it.meta.size_bytes,
        }
    }

    pub fn kind_enum(&self) -> ItemKind {
        ItemKind::ALL.iter().copied().find(|k| k.as_str() == self.kind).unwrap_or(ItemKind::File)
    }
}

/// Lowercased alphanumeric runs.
pub fn tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in s.to_lowercase().chars() {
        if ch.is_alphanumeric() {
            cur.push(ch);
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn char_trigrams(tok: &str, out: &mut Vec<String>) {
    let chars: Vec<char> = format!("<{tok}>").chars().collect();
    if chars.len() < 3 {
        return;
    }
    for i in 0..=chars.len() - 3 {
        let g: String = chars[i..i + 3].iter().collect();
        out.push(format!("g:{g}"));
    }
}

/// Feature strings, in a deterministic order, capped at MAX_FEATURES.
pub fn feature_strings(r: &ItemRecord) -> Vec<String> {
    let mut f = Vec::new();
    f.push(format!("k:{}", r.kind));
    let name = if r.kind == "file" { file_stem(&r.name) } else { r.name.as_str() };
    for t in tokens(name) {
        char_trigrams(&t, &mut f);
        f.push(format!("n:{t}"));
    }
    if let Some(e) = &r.extension {
        f.push(format!("e:{}", e.to_lowercase()));
    }
    if let Some(x) = &r.exe {
        for t in tokens(file_stem(x)) {
            f.push(format!("x:{t}"));
        }
    }
    if let Some(t) = &r.target {
        let parts: Vec<&str> = t.split(['\\', '/']).filter(|p| !p.is_empty()).collect();
        let start = parts.len().saturating_sub(3);
        for p in &parts[start..] {
            for tok in tokens(p) {
                f.push(format!("t:{tok}"));
            }
        }
    }
    if let Some(p) = &r.publisher {
        for t in tokens(p) {
            f.push(format!("p:{t}"));
        }
    }
    if let Some(d) = &r.description {
        for t in tokens(d) {
            f.push(format!("d:{t}"));
        }
    }
    for c in r.folder_context.iter().take(12) {
        let lc = c.to_lowercase();
        if let Some(i) = lc.rfind('.') {
            if i > 0 && i + 1 < lc.len() {
                f.push(format!("ce:{}", &lc[i + 1..]));
            }
        }
        f.push(format!("c:{lc}"));
    }
    f.truncate(MAX_FEATURES);
    f
}

pub fn hashed_features(r: &ItemRecord, buckets: usize) -> Vec<u32> {
    feature_strings(r).iter().map(|s| fnv1a32(s.as_bytes()) % buckets as u32).collect()
}

pub fn dense_features(r: &ItemRecord) -> [f32; DENSE_DIM] {
    let mut d = [0f32; DENSE_DIM];
    d[r.kind_enum().index()] = 1.0;
    let rc = r.usage.as_ref().and_then(|u| u.run_count);
    let ub = match rc {
        None => 0,
        Some(0) => 1,
        Some(1..=4) => 2,
        Some(5..=29) => 3,
        Some(_) => 4,
    };
    d[6 + ub] = 1.0;
    if let Some(days) = r.usage.as_ref().and_then(|u| u.last_used_days) {
        d[11] = (-(days as f32) / 30.0).exp();
    }
    if let Some(c) = &r.icon_colors {
        if c.len() == 9 {
            d[12..21].copy_from_slice(c);
        }
    }
    if let Some(s) = r.size_bytes {
        d[21] = ((s as f64 + 1.0).log10() / 10.0) as f32;
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tokenizer() {
        assert_eq!(tokens("Visual Studio Code - Shortcut"), vec!["visual", "studio", "code", "shortcut"]);
        assert_eq!(tokens("Ünïcødé_名前 v2.0"), vec!["ünïcødé", "名前", "v2", "0"]);
    }
    #[test]
    fn features_deterministic() {
        let r = ItemRecord { kind: "file".into(), name: "Calc HW 7.pdf".into(), extension: Some("pdf".into()), ..Default::default() };
        let f = feature_strings(&r);
        assert_eq!(f[0], "k:file");
        assert!(f.contains(&"n:hw".to_string()));
        assert!(f.contains(&"g:<hw".to_string()));
        assert!(f.contains(&"e:pdf".to_string()));
        assert!(!f.iter().any(|s| s == "n:pdf"));
    }
}
