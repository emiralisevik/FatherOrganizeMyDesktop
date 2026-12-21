//! Transaction management, recovery journal, and filesystem abstraction.

pub mod fsops;
pub mod journal;
pub mod recovery;
pub mod transaction;

pub use fsops::{FileSystem, RealFs};
pub use journal::{Journal, JournalStore, OpKind, OpStatus, SavedPosition, TxnState};
pub use transaction::{rollback_journal, RollbackReport, Transaction};
