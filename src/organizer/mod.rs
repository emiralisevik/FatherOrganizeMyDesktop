//! Model A: the Organizer. Produces category, confidence, secondary categories,
//! placement preference and a suggested group key for each desktop item.
//! It never touches the filesystem.

pub mod features;
pub mod model;
pub mod rules;

use crate::types::{Category, DesktopItem, Grouping, ItemKind, Placement};
use crate::util::HUE_BIN_NAMES;
use features::ItemRecord;
use model::OrganizerModel;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClassSource {
    /// Organizer model, above its confidence threshold.
    Model,
    /// Model was unsure; a rule matched.
    RulesLowConfidence,
    /// No trained model in this build; rules only.
    RulesNoModel,
    /// Hard evidence (install path, engine files, launcher URL, folder contents) overruled the model.
    StrongEvidence,
    /// Nothing was confident; conservative default.
    ConservativeDefault,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Classification {
    pub category: Category,
    pub confidence: f32,
    pub secondary: Vec<(Category, f32)>,
    pub placement: Placement,
    pub source: ClassSource,
    /// True when the item should not be relocated into a folder because we are unsure.
    pub conservative: bool,
    /// Human-readable reason when hard evidence decided the category.
    #[serde(default)]
    pub evidence: Option<String>,
}

pub struct Organizer {
    model: Option<OrganizerModel>,
}

impl Organizer {
    /// Loads the model embedded at build time, if present.
    pub fn load_embedded() -> Organizer {
        let model = crate::embedded::ORGANIZER.and_then(|b| match OrganizerModel::from_bytes(b) {
            Ok(m) => Some(m),
            Err(e) => {
                crate::diagnostics::log(&format!("organizer model unusable, using rules: {e}"));
                None
            }
        });
        Organizer { model }
    }

    pub fn with_model(model: Option<OrganizerModel>) -> Organizer {
        Organizer { model }
    }

    pub fn has_model(&self) -> bool {
        self.model.is_some()
    }

    pub fn model(&self) -> Option<&OrganizerModel> {
        self.model.as_ref()
    }

    pub fn classify(&self, item: &DesktopItem) -> Classification {
        let rec = ItemRecord::from_item(item);
        let mut c = self.classify_record(&rec);
        if let Some((cat, conf, why)) = rules::strong(item) {
            // The model may keep a confident non-game verdict against a mere launcher URL.
            let soft = conf < 0.85 && c.source == ClassSource::Model && c.confidence >= 0.75 && c.category.is_app() && c.category != cat;
            if soft {
                return c;
            }
            if cat != c.category {
                c.secondary.insert(0, (c.category, c.confidence));
                c.secondary.truncate(2);
            }
            c.category = cat;
            c.confidence = conf;
            c.source = ClassSource::StrongEvidence;
            c.conservative = false;
            c.evidence = Some(why);
        }
        // Hard overrides that no model should get to argue with.
        if item.kind == ItemKind::Virtual {
            c.placement = Placement::Pin;
        }
        if item.kind == ItemKind::Folder && item.meta.is_project_dir && c.category != Category::CodeProject {
            c.secondary.insert(0, (c.category, c.confidence));
            c.category = Category::CodeProject;
            c.confidence = c.confidence.max(0.8);
        }
        if !item.kind.is_app() && c.placement == Placement::Pin {
            c.placement = Placement::Group;
        }
        c
    }

    pub fn classify_record(&self, rec: &ItemRecord) -> Classification {
        let app = rec.kind_enum().is_app();
        let default_place = if app { Placement::Group } else { Placement::FileAway };
        if let Some(m) = &self.model {
            let p = m.predict(rec);
            let mut ranked: Vec<(Category, f32)> =
                p.category_probs.iter().enumerate().map(|(i, v)| (Category::from_index(i), *v)).collect();
            ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
            let (best, conf) = ranked[0];
            let secondary: Vec<(Category, f32)> = ranked[1..].iter().filter(|(_, v)| *v >= 0.12).take(2).copied().collect();
            let pi = (0..3).max_by(|a, b| p.placement_probs[*a].partial_cmp(&p.placement_probs[*b]).unwrap()).unwrap();
            let placement = Placement::ALL[pi];
            if conf >= m.threshold {
                return Classification { category: best, confidence: conf, secondary, placement, source: ClassSource::Model, conservative: false, evidence: None };
            }
            if let Some((cat, rc)) = rules::classify(rec) {
                return Classification {
                    category: cat,
                    confidence: rc.min(conf.max(0.5)),
                    secondary: ranked.iter().filter(|(c, v)| *c != cat && *v >= 0.12).take(2).copied().collect(),
                    placement: default_place,
                    source: ClassSource::RulesLowConfidence,
                    conservative: false,
                    evidence: None,
                };
            }
            return Classification {
                category: if app { Category::MiscApp } else { Category::MiscFile },
                confidence: conf,
                secondary: ranked.into_iter().take(2).collect(),
                placement: default_place,
                source: ClassSource::ConservativeDefault,
                conservative: true,
                evidence: None,
            };
        }
        match rules::classify(rec) {
            Some((cat, rc)) => Classification {
                category: cat,
                confidence: rc,
                secondary: vec![],
                placement: default_place,
                source: ClassSource::RulesNoModel,
                conservative: false,
                evidence: None,
            },
            None => Classification {
                category: if app { Category::MiscApp } else { Category::MiscFile },
                confidence: 0.0,
                secondary: vec![],
                placement: default_place,
                source: ClassSource::RulesNoModel,
                conservative: true,
                evidence: None,
            },
        }
    }
}

/// Usage tiers for "By usage" grouping.
pub fn usage_tier(item: &DesktopItem) -> Option<&'static str> {
    let u = item.meta.usage.as_ref()?;
    let rc = u.run_count?;
    let recent = u.last_used_days.map(|d| d <= 14).unwrap_or(false);
    Some(match (rc, recent) {
        (r, true) if r >= 10 => "Daily drivers",
        (r, _) if r >= 10 => "Regulars",
        (r, _) if r >= 2 => "Occasional",
        _ => "Rarely used",
    })
}

/// Group key/title for an item given the user's grouping preference.
/// `usage_reliable` says whether enough items have usage data to trust usage grouping.
pub fn group_for(item: &DesktopItem, class: &Classification, grouping: Grouping, usage_reliable: bool) -> (String, String) {
    let purpose = || (format!("cat:{}", class.category.as_str()), class.category.title().to_string());
    match grouping {
        Grouping::Purpose => purpose(),
        Grouping::Usage if usage_reliable => match usage_tier(item) {
            Some(t) => (format!("use:{t}"), t.to_string()),
            None => ("use:unknown".into(), "Rarely used".into()),
        },
        Grouping::Usage => purpose(),
        Grouping::Color => {
            let bin = item.meta.icon.as_ref().map(|i| i.dominant_bin()).unwrap_or(8);
            (format!("col:{bin}"), HUE_BIN_NAMES[bin].to_string())
        }
        Grouping::Automatic => purpose(),
    }
}
