//! Organization as a recoverable transaction.
//!
//! Invariants:
//! * every op is journaled as `Pending` before it runs and `Done` after;
//! * a move never overwrites (the OS call itself refuses an existing target);
//! * nothing is ever permanently deleted: removals are staged, then recycled on accept;
//! * rollback works from the journal alone, so it also works after a crash.

use super::fsops::{is_already_exists, is_skippable, FileSystem};
use super::journal::{Conflict, Journal, JournalStore, OpKind, OpRecord, OpStatus, SavedPosition, TxnState};
use crate::error::{Error, Result};
use crate::types::Mode;
use crate::util::unique_path;
use std::path::{Path, PathBuf};

pub struct Transaction<'a> {
    pub journal: Journal,
    store: &'a JournalStore,
    fs: &'a dyn FileSystem,
}

#[derive(Clone, Debug, Default)]
pub struct ApplyReport {
    pub done: usize,
    pub skipped: Vec<(PathBuf, String)>,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct RollbackReport {
    pub restored: usize,
    pub removed_dirs: usize,
    pub kept_dirs: Vec<PathBuf>,
    pub conflicts: Vec<Conflict>,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct CommitReport {
    pub recycled: usize,
    pub kept_in_staging: Vec<PathBuf>,
}

impl<'a> Transaction<'a> {
    pub fn begin(store: &'a JournalStore, fs: &'a dyn FileSystem, mode: Mode, desktop_dir: PathBuf, original_positions: Vec<SavedPosition>) -> Result<Transaction<'a>> {
        if let Some(existing) = store.load_active()? {
            if !matches!(existing.state, TxnState::Committed | TxnState::RolledBack | TxnState::Undone) {
                return Err(Error::new("another organization is still pending; recover it first"));
            }
        }
        let mut j = Journal::new(mode, desktop_dir, &store.staging_root());
        j.original_positions = original_positions;
        store.save_active(&j)?;
        Ok(Transaction { journal: j, store, fs })
    }

    pub fn from_journal(journal: Journal, store: &'a JournalStore, fs: &'a dyn FileSystem) -> Transaction<'a> {
        Transaction { journal, store, fs }
    }

    fn push(&mut self, kind: OpKind, src: PathBuf, dst: PathBuf) {
        let seq = self.journal.ops.len();
        self.journal.ops.push(OpRecord { seq, kind, src, dst, status: OpStatus::Pending, fingerprint: None, note: None });
    }

    pub fn plan_create_dir(&mut self, path: PathBuf) {
        self.push(OpKind::CreateDir, PathBuf::new(), path);
    }

    pub fn plan_move(&mut self, src: PathBuf, dst: PathBuf) {
        self.push(OpKind::Move, src, dst);
    }

    /// Stages an item for removal. Returns the staging path.
    pub fn plan_stage(&mut self, src: PathBuf) -> PathBuf {
        let name = src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "item".into());
        let dst = self.journal.staging_dir.join(format!("{:04}_{}", self.journal.ops.len(), name));
        self.push(OpKind::Stage, src, dst.clone());
        dst
    }

    fn persist(&self) -> Result<()> {
        self.store.save_active(&self.journal)
    }

    /// Pre-flight checks. Invalid ops are marked Skipped (with a reason) rather than
    /// executed; fatal conditions return an error before anything changes.
    pub fn validate(&mut self) -> Result<Vec<String>> {
        let fs = self.fs;
        let desk = self.journal.desktop_dir.clone();
        if !fs.exists(&desk) {
            return Err(Error::new(format!("desktop folder {} not found", desk.display())));
        }
        if !fs.is_dir_writable(&desk) {
            return Err(Error::new("the desktop folder is not writable"));
        }
        let mut warnings = Vec::new();
        let planned_dirs: Vec<PathBuf> = self.journal.ops.iter().filter(|o| o.kind == OpKind::CreateDir).map(|o| o.dst.clone()).collect();
        let mut claimed: Vec<PathBuf> = Vec::new();
        let mut staging_bytes = 0u64;
        let cross_volume = !fs.same_volume(&desk, &self.store.staging_root());
        for op in self.journal.ops.iter_mut() {
            let reason = match op.kind {
                OpKind::CreateDir => {
                    if fs.exists(&op.dst) {
                        Some("folder already exists (will be reused, not created)".to_string())
                    } else {
                        None
                    }
                }
                OpKind::Move | OpKind::Stage => {
                    if !fs.exists(&op.src) {
                        Some("source no longer exists".into())
                    } else if fs.is_reparse_point(&op.src) {
                        Some("symbolic link or junction: left untouched".into())
                    } else if fs.exists(&op.dst) || claimed.contains(&op.dst) {
                        Some("naming conflict at destination".into())
                    } else if op.kind == OpKind::Move {
                        let parent = op.dst.parent().map(Path::to_path_buf).unwrap_or_default();
                        if !(fs.exists(&parent) || planned_dirs.contains(&parent)) {
                            Some("destination folder missing".into())
                        } else if fs.exists(&parent) && fs.is_reparse_point(&parent) {
                            Some("destination is a link/junction".into())
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                }
            };
            match reason {
                Some(r) if op.kind == OpKind::CreateDir => {
                    op.status = OpStatus::Skipped;
                    op.note = Some(r);
                }
                Some(r) => {
                    warnings.push(format!("{}: {r}", op.src.display()));
                    op.status = OpStatus::Skipped;
                    op.note = Some(r);
                }
                None => {
                    if op.kind != OpKind::CreateDir {
                        op.fingerprint = fs.fingerprint(&op.src);
                        claimed.push(op.dst.clone());
                        if op.kind == OpKind::Stage && cross_volume {
                            staging_bytes += op.fingerprint.map(|f| f.size).unwrap_or(0);
                        }
                    }
                }
            }
        }
        if staging_bytes > 0 {
            if let Some(free) = fs.free_space(&self.store.staging_root()) {
                if free < staging_bytes + 16 * 1024 * 1024 {
                    return Err(Error::new("not enough disk space to stage items safely"));
                }
            }
        }
        self.persist()?;
        Ok(warnings)
    }

    /// Executes pending ops. Locked/protected items are skipped; any other error
    /// stops and rolls back everything already done.
    pub fn apply(&mut self, progress: &mut dyn FnMut(&str)) -> Result<ApplyReport> {
        self.journal.state = TxnState::Applying;
        self.persist()?;
        if self.journal.ops.iter().any(|o| o.kind == OpKind::Stage && o.status == OpStatus::Pending) {
            self.fs.create_dir_all(&self.journal.staging_dir)?;
        }
        let mut report = ApplyReport::default();
        let total = self.journal.ops.iter().filter(|o| o.status == OpStatus::Pending).count();
        let mut n = 0;
        for i in 0..self.journal.ops.len() {
            if self.journal.ops[i].status != OpStatus::Pending {
                continue;
            }
            n += 1;
            if n % 10 == 1 || n == total {
                progress(&format!("Moving things around ({n}/{total})..."));
            }
            let op = self.journal.ops[i].clone();
            // Pending state is already on disk (persisted in validate/previous step).
            let res = match op.kind {
                OpKind::CreateDir => self.fs.create_dir(&op.dst),
                OpKind::Move => self.fs.move_no_replace(&op.src, &op.dst),
                OpKind::Stage => self.fs.move_allow_copy(&op.src, &op.dst),
            };
            match res {
                Ok(()) => {
                    self.journal.ops[i].status = OpStatus::Done;
                    report.done += 1;
                }
                Err(e) if op.kind == OpKind::CreateDir && is_already_exists(&e) => {
                    self.journal.ops[i].status = OpStatus::Skipped;
                    self.journal.ops[i].note = Some("folder appeared meanwhile; reused".into());
                }
                Err(e) if is_skippable(&e) || is_already_exists(&e) => {
                    self.journal.ops[i].status = OpStatus::Skipped;
                    self.journal.ops[i].note = Some(format!("skipped: {e}"));
                    report.skipped.push((op.src.clone(), e.to_string()));
                    // Moves into a folder we failed to create must not run.
                    if op.kind == OpKind::CreateDir {
                        for later in self.journal.ops.iter_mut().skip(i + 1) {
                            if later.dst.parent() == Some(op.dst.as_path()) && later.status == OpStatus::Pending {
                                later.status = OpStatus::Skipped;
                                later.note = Some("destination folder could not be created".into());
                            }
                        }
                    }
                }
                Err(e) => {
                    self.journal.ops[i].status = OpStatus::Failed;
                    self.journal.ops[i].note = Some(e.to_string());
                    self.persist()?;
                    let rb = self.rollback();
                    return Err(Error::new(format!(
                        "stopped safely after an error on {}: {e}. Rolled back {} operation(s).",
                        op.src.display(),
                        rb.restored
                    )));
                }
            }
            self.persist()?;
        }
        Ok(report)
    }

    pub fn mark_preview(&mut self, applied: Vec<SavedPosition>, auto_arrange_was_on: bool) -> Result<()> {
        self.journal.applied_positions = applied;
        self.journal.auto_arrange_was_on = auto_arrange_was_on;
        self.journal.state = TxnState::Preview;
        self.persist()
    }

    pub fn note(&mut self, s: impl Into<String>) {
        self.journal.notes.push(s.into());
    }

    /// Accepts the preview: staged items go to the Recycle Bin (or stay staged if
    /// the volume has none), journal moves to history as the undo snapshot.
    pub fn commit(&mut self) -> Result<CommitReport> {
        self.journal.state = TxnState::Committing;
        self.persist()?;
        let report = finish_commit(&mut self.journal, self.fs);
        self.journal.state = TxnState::Committed;
        self.store.archive_active(&self.journal)?;
        Ok(report)
    }

    pub fn rollback(&mut self) -> RollbackReport {
        rollback_journal(&mut self.journal, self.store, self.fs)
    }
}

pub(crate) fn finish_commit(j: &mut Journal, fs: &dyn FileSystem) -> CommitReport {
    let mut report = CommitReport::default();
    for op in j.ops.iter_mut().filter(|o| o.kind == OpKind::Stage && o.status == OpStatus::Done) {
        match fs.recycle(&op.dst) {
            Ok(()) => {
                op.status = OpStatus::Recycled;
                report.recycled += 1;
            }
            Err(e) => {
                op.note = Some(format!("kept in staging: {e}"));
                report.kept_in_staging.push(op.dst.clone());
            }
        }
    }
    let _ = fs.remove_empty_dir(&j.staging_dir);
    report
}

fn preserve_name(original: &Path, fs: &dyn FileSystem) -> PathBuf {
    let dir = original.parent().unwrap_or(Path::new("."));
    let name = original.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let is_dir = fs.fingerprint(original).map(|f| f.is_dir).unwrap_or(false);
    let tagged = match name.rfind('.') {
        Some(i) if i > 0 && !is_dir => format!("{} (FOMD restored){}", &name[..i], &name[i..]),
        _ => format!("{name} (FOMD restored)"),
    };
    unique_path(dir, &tagged, is_dir, &|p| fs.exists(p))
}

/// Reverses a journal. Works for live transactions, crashed ones, and committed
/// ones (undo). Never overwrites: conflicting versions are both preserved.
pub fn rollback_journal(j: &mut Journal, store: &JournalStore, fs: &dyn FileSystem) -> RollbackReport {
    let undoing_commit = j.state == TxnState::Committed;
    j.state = TxnState::RollingBack;
    let _ = if undoing_commit { store.save_history(j) } else { store.save_active(j) };
    let mut rep = RollbackReport::default();
    for i in (0..j.ops.len()).rev() {
        let op = j.ops[i].clone();
        if !matches!(op.status, OpStatus::Done | OpStatus::Pending | OpStatus::Failed | OpStatus::Recycled) {
            continue;
        }
        let new_status = match op.kind {
            OpKind::CreateDir => {
                if op.status == OpStatus::Done || (op.status == OpStatus::Pending && fs.exists(&op.dst)) {
                    match fs.remove_empty_dir(&op.dst) {
                        Ok(()) => {
                            rep.removed_dirs += 1;
                            OpStatus::RolledBack
                        }
                        Err(_) if !fs.exists(&op.dst) => OpStatus::RolledBack,
                        Err(_) => {
                            rep.kept_dirs.push(op.dst.clone());
                            rep.notes.push(format!("kept {} because it is not empty", op.dst.display()));
                            OpStatus::RolledBack
                        }
                    }
                } else {
                    OpStatus::RolledBack
                }
            }
            OpKind::Move | OpKind::Stage => {
                if op.status == OpStatus::Recycled {
                    rep.notes.push(format!("{} is in the Recycle Bin; restore it from there if you want it back", op.src.display()));
                    continue;
                }
                let src_exists = fs.exists(&op.src);
                let dst_exists = fs.exists(&op.dst);
                let mv = |a: &Path, b: &Path| if op.kind == OpKind::Stage { fs.move_allow_copy(a, b) } else { fs.move_no_replace(a, b) };
                match (src_exists, dst_exists) {
                    (false, true) => match mv(&op.dst, &op.src) {
                        Ok(()) => {
                            rep.restored += 1;
                            OpStatus::RolledBack
                        }
                        Err(e) => {
                            let c = Conflict { original: op.src.clone(), preserved_as: Some(op.dst.clone()), detail: format!("could not move back: {e}") };
                            rep.conflicts.push(c.clone());
                            j.conflicts.push(c);
                            OpStatus::Conflict
                        }
                    },
                    (true, true) => {
                        let src_unchanged = op.fingerprint.is_some() && fs.fingerprint(&op.src).map(|f| Some(f) == op.fingerprint).unwrap_or(false);
                        if op.status == OpStatus::Pending && src_unchanged {
                            // the move never happened; dst belongs to someone else
                            OpStatus::RolledBack
                        } else {
                            // something new appeared at the original path: keep both
                            let keep = preserve_name(&op.src, fs);
                            match mv(&op.dst, &keep) {
                                Ok(()) => {
                                    let c = Conflict {
                                        original: op.src.clone(),
                                        preserved_as: Some(keep.clone()),
                                        detail: "a different item now exists at the original location; both were kept".into(),
                                    };
                                    rep.conflicts.push(c.clone());
                                    j.conflicts.push(c);
                                    rep.restored += 1;
                                    OpStatus::Conflict
                                }
                                Err(e) => {
                                    let c = Conflict { original: op.src.clone(), preserved_as: Some(op.dst.clone()), detail: format!("left in place: {e}") };
                                    rep.conflicts.push(c.clone());
                                    j.conflicts.push(c);
                                    OpStatus::Conflict
                                }
                            }
                        }
                    }
                    (true, false) => OpStatus::RolledBack,
                    (false, false) => {
                        let c = Conflict { original: op.src.clone(), preserved_as: None, detail: "item was moved or deleted outside FOMD".into() };
                        rep.conflicts.push(c.clone());
                        j.conflicts.push(c);
                        OpStatus::Conflict
                    }
                }
            }
        };
        j.ops[i].status = new_status;
        let _ = if undoing_commit { store.save_history(j) } else { store.save_active(j) };
    }
    let _ = fs.remove_empty_dir(&j.staging_dir);
    if undoing_commit {
        j.state = TxnState::Undone;
        let _ = store.save_history(j);
    } else {
        j.state = TxnState::RolledBack;
        let _ = store.archive_active(j);
    }
    rep
}
