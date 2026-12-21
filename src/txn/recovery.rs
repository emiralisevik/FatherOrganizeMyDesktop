//! Startup recovery: if FOMD crashed, was killed, or lost power during a
//! preview, the active journal is still on disk. Restore the original desktop.

use super::fsops::FileSystem;
use super::journal::{Journal, JournalStore, TxnState};
use super::transaction::{finish_commit, rollback_journal, RollbackReport};
use crate::error::Result;

#[derive(Debug)]
pub enum Recovery {
    Nothing,
    /// An unfinished preview was rolled back. Icon positions still need restoring by the caller.
    RolledBack { journal: Journal, report: RollbackReport },
    /// The user had accepted; the crash happened while recycling staged items. Commit was finished.
    CommitFinished { journal: Journal },
}

pub fn recover(store: &JournalStore, fs: &dyn FileSystem) -> Result<Recovery> {
    let Some(mut j) = store.load_active()? else {
        return Ok(Recovery::Nothing);
    };
    match j.state {
        TxnState::Committed | TxnState::RolledBack | TxnState::Undone => {
            store.archive_active(&j)?;
            Ok(Recovery::Nothing)
        }
        TxnState::Committing => {
            finish_commit(&mut j, fs);
            j.state = TxnState::Committed;
            j.notes.push("commit completed during recovery".into());
            store.archive_active(&j)?;
            Ok(Recovery::CommitFinished { journal: j })
        }
        TxnState::Preparing | TxnState::Applying | TxnState::Preview | TxnState::RollingBack => {
            j.notes.push(format!("recovered from interrupted state {:?}", j.state));
            let report = rollback_journal(&mut j, store, fs);
            Ok(Recovery::RolledBack { journal: j, report })
        }
    }
}
