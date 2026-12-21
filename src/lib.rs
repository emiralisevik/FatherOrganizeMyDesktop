//! FatherOrganizeMyDesktop (FOMD) library.
//!
//! Module map:
//! * `shell`        – Windows Shell integration (desktop view, paths, wallpaper)
//! * `scanner`      – desktop scanner
//! * `metadata`     – metadata + icon extraction
//! * `organizer`    – Model A inference + labelled rule-based fallback
//! * `layout`       – deterministic layout generation
//! * `preview`      – preview rendering for the Inspector
//! * `inspector`    – Model B inference, analytic fallback, geometry checks
//! * `review`       – self-review loop
//! * `plan`         – turns classifications into file/icon plans
//! * `txn`          – transactions, recovery journal, filesystem ops
//! * `engine`       – orchestration, undo history, recovery
//! * `settings`, `diagnostics`
//! * `ui`           – native Win32 interface (Windows only)

pub mod diagnostics;
pub mod engine;
pub mod error;
pub mod inspector;
pub mod layout;
pub mod metadata;
pub mod model_format;
pub mod organizer;
pub mod plan;
pub mod preview;
pub mod review;
pub mod scanner;
pub mod settings;
pub mod shell;
pub mod txn;
pub mod types;
pub mod util;

#[cfg(windows)]
pub mod ui;

/// Model weights embedded at build time (None if not trained yet).
pub mod embedded {
    include!(concat!(env!("OUT_DIR"), "/embedded_models.rs"));
}
