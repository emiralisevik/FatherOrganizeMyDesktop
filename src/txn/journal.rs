//! Recovery journal: every planned operation is written to disk *before* it is
//! executed and marked done *after*. Writes are atomic (temp file + flush +
//! rename) so a power cut leaves either the old or the new journal, never half.

use super::fsops::Fingerprint;
use crate::error::Result;
use crate::types::{Mode, Point};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const JOURNAL_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TxnState {
    /// Validating; nothing on disk changed yet.
    Preparing,
    /// Operations being executed.
    Applying,
    /// Applied; waiting for the user to accept or reject.
    Preview,
    /// User accepted; staged removals being recycled.
    Committing,
    Committed,
    RollingBack,
    RolledBack,
    /// A committed transaction that was later undone.
    Undone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpKind {
    CreateDir,
    Move,
    /// Move into the staging area, pending removal (recycled on accept).
    Stage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpStatus {
    Pending,
    Done,
    Skipped,
    Failed,
    RolledBack,
    /// Staged item sent to the Recycle Bin after acceptance.
    Recycled,
    /// Could not restore; see the transaction's conflicts.
    Conflict,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OpRecord {
    pub seq: usize,
    pub kind: OpKind,
    pub src: PathBuf,
    pub dst: PathBuf,
    pub status: OpStatus,
    pub fingerprint: Option<Fingerprint>,
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedPosition {
    pub key: String,
    pub pos: Point,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Conflict {
    pub original: PathBuf,
    pub preserved_as: Option<PathBuf>,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Journal {
    pub version: u32,
    pub id: String,
    pub created_unix: u64,
    pub state: TxnState,
    pub mode: Mode,
    pub desktop_dir: PathBuf,
    pub staging_dir: PathBuf,
    pub ops: Vec<OpRecord>,
    /// Icon positions before FOMD touched anything.
    pub original_positions: Vec<SavedPosition>,
    /// Icon positions FOMD applied (to restore after an undo of an undo, and for diagnostics).
    pub applied_positions: Vec<SavedPosition>,
    /// Original FWF_AUTOARRANGE state if FOMD turned it off temporarily.
    pub auto_arrange_was_on: bool,
    pub conflicts: Vec<Conflict>,
    /// Inspector scores of every candidate (debugging/performance evaluation).
    pub candidate_scores: Vec<serde_json::Value>,
    pub notes: Vec<String>,
}

impl Journal {
    pub fn new(mode: Mode, desktop_dir: PathBuf, staging_root: &Path) -> Journal {
        let id = crate::util::new_txn_id();
        Journal {
            version: JOURNAL_VERSION,
            staging_dir: staging_root.join(&id),
            id,
            created_unix: crate::util::unix_now(),
            state: TxnState::Preparing,
            mode,
            desktop_dir,
            ops: vec![],
            original_positions: vec![],
            applied_positions: vec![],
            auto_arrange_was_on: false,
            conflicts: vec![],
            candidate_scores: vec![],
            notes: vec![],
        }
    }
}

/// Where journals live. `root` is `%LOCALAPPDATA%\FOMD` in the app and a temp dir in tests.
#[derive(Clone, Debug)]
pub struct JournalStore {
    pub root: PathBuf,
}

impl JournalStore {
    pub fn new(root: impl Into<PathBuf>) -> Result<JournalStore> {
        let s = JournalStore { root: root.into() };
        std::fs::create_dir_all(s.history_dir())?;
        std::fs::create_dir_all(s.staging_root())?;
        Ok(s)
    }
    pub fn active_path(&self) -> PathBuf {
        self.root.join("active-transaction.json")
    }
    pub fn history_dir(&self) -> PathBuf {
        self.root.join("history")
    }
    pub fn staging_root(&self) -> PathBuf {
        self.root.join("staging")
    }

    fn write_atomic(path: &Path, j: &Journal) -> Result<()> {
        let tmp = path.with_extension("json.tmp");
        {
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(&serde_json::to_vec_pretty(j)?)?;
            f.sync_all()?;
        }
        // Replacing our *own* journal file is intended here (std rename replaces on Windows).
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn save_active(&self, j: &Journal) -> Result<()> {
        Self::write_atomic(&self.active_path(), j)
    }

    pub fn load_active(&self) -> Result<Option<Journal>> {
        let p = self.active_path();
        if !p.exists() {
            // A crash between temp write and rename leaves only the temp file.
            let tmp = p.with_extension("json.tmp");
            if tmp.exists() {
                if let Ok(j) = serde_json::from_slice::<Journal>(&std::fs::read(&tmp)?) {
                    return Ok(Some(j));
                }
            }
            return Ok(None);
        }
        Ok(Some(serde_json::from_slice(&std::fs::read(&p)?)?))
    }

    /// Moves the active journal into history (after commit or rollback).
    pub fn archive_active(&self, j: &Journal) -> Result<()> {
        let dst = self.history_dir().join(format!("{}.json", j.id));
        Self::write_atomic(&dst, j)?;
        let _ = std::fs::remove_file(self.active_path());
        let _ = std::fs::remove_file(self.active_path().with_extension("json.tmp"));
        self.prune_history(20);
        Ok(())
    }

    pub fn save_history(&self, j: &Journal) -> Result<()> {
        Self::write_atomic(&self.history_dir().join(format!("{}.json", j.id)), j)
    }

    pub fn history(&self) -> Vec<Journal> {
        let mut v: Vec<Journal> = std::fs::read_dir(self.history_dir())
            .map(|rd| rd.flatten().filter_map(|e| std::fs::read(e.path()).ok()).filter_map(|b| serde_json::from_slice(&b).ok()).collect())
            .unwrap_or_default();
        v.sort_by(|a: &Journal, b: &Journal| b.created_unix.cmp(&a.created_unix).then(b.id.cmp(&a.id)));
        v
    }

    /// Most recent committed (and not yet undone) transaction.
    pub fn last_committed(&self) -> Option<Journal> {
        self.history().into_iter().find(|j| j.state == TxnState::Committed)
    }

    fn prune_history(&self, keep: usize) {
        let h = self.history();
        for j in h.iter().skip(keep) {
            if j.state != TxnState::Committed {
                let _ = std::fs::remove_file(self.history_dir().join(format!("{}.json", j.id)));
            }
        }
    }
}
