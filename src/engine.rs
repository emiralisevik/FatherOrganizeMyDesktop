//! Orchestrates one organization request end to end:
//! snapshot → scan → classify → plan → review loop → transaction → live preview,
//! and the accept / retry / cancel / undo / recovery paths.

use crate::error::{Error, Result};
use crate::inspector::{Inspector, Judge};
use crate::layout::{self, Grid, LayoutParams};
use crate::metadata::MetadataProvider;
use crate::organizer::Organizer;
use crate::plan::{self, Plan};
use crate::review::{self, ReviewInput, ReviewOutcome, Verdict};
use crate::scanner::{self, Snapshot};
use crate::shell::{DesktopPaths, ViewFactory, WallpaperSource};
use crate::txn::journal::{Journal, SavedPosition};
use crate::txn::recovery::{self, Recovery};
use crate::txn::{rollback_journal, FileSystem, JournalStore, RollbackReport, Transaction};
use crate::types::{Grouping, Mode, Point, RgbImage};
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoArrangeChoice {
    Ask,
    TurnOffTemporarily,
    LeaveOn,
}

#[derive(Clone, Debug)]
pub struct Request {
    pub mode: Mode,
    pub grouping: Grouping,
    pub auto_arrange: AutoArrangeChoice,
}

#[derive(Clone, Debug)]
pub struct PreviewSummary {
    pub verdict: Verdict,
    /// Inspector remark: None when approved on the first try.
    pub remark: Option<String>,
    pub lines: Vec<String>,
    pub overall: Option<f32>,
    pub attempts: Vec<Option<f32>>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug)]
pub enum Outcome {
    Preview(PreviewSummary),
    NothingToDo(String),
    Cancelled(String),
    NeedsAutoArrangeDecision,
}

/// Per-request session state used by "Nope. Do it again."
#[derive(Clone, Debug)]
struct Session {
    request: Request,
    variation: usize,
    shown: HashSet<u64>,
}

/// Everything decided before any file or icon is touched.
pub struct Prepared {
    pub snap: Snapshot,
    pub plan: Plan,
    pub outcome: Option<ReviewOutcome>,
    pub chosen_layout: Option<crate::layout::Layout>,
    pub grid: Grid,
    pub info: crate::types::ViewInfo,
    pub wallpapers: Vec<RgbImage>,
}

pub struct Engine {
    pub fs: Arc<dyn FileSystem>,
    pub views: Arc<dyn ViewFactory>,
    pub meta: Arc<dyn MetadataProvider>,
    pub wallpaper: Arc<dyn WallpaperSource>,
    pub paths: DesktopPaths,
    pub store: JournalStore,
    organizer: Option<Organizer>,
    judge: Option<Box<dyn Judge + Send>>,
    session: Option<Session>,
    /// How long to wait for Explorer to notice file changes.
    pub view_settle: Duration,
}

impl Engine {
    pub fn new(fs: Arc<dyn FileSystem>, views: Arc<dyn ViewFactory>, meta: Arc<dyn MetadataProvider>, wallpaper: Arc<dyn WallpaperSource>, paths: DesktopPaths, store: JournalStore) -> Engine {
        Engine { fs, views, meta, wallpaper, paths, store, organizer: None, judge: None, session: None, view_settle: Duration::from_secs(6) }
    }

    /// Replace the judge (tests use scripted inspectors).
    pub fn set_judge(&mut self, j: Box<dyn Judge + Send>) {
        self.judge = Some(j);
    }
    pub fn set_organizer(&mut self, o: Organizer) {
        self.organizer = Some(o);
    }

    fn organizer(&mut self) -> &Organizer {
        // Models load lazily, on first use only.
        self.organizer.get_or_insert_with(Organizer::load_embedded)
    }

    fn judge(&mut self) -> &dyn Judge {
        if self.judge.is_none() {
            self.judge = Some(Box::new(Inspector::load_embedded()));
        }
        self.judge.as_deref().unwrap()
    }

    pub fn has_preview(&self) -> bool {
        matches!(self.store.load_active(), Ok(Some(j)) if j.state == crate::txn::TxnState::Preview)
    }

    // ------------------------------------------------------------ organize

    /// Starts a session without running it (used by read-only previews).
    pub fn begin_session(&mut self, req: Request) {
        self.session = Some(Session { request: req, variation: 0, shown: HashSet::new() });
    }

    pub fn organize(&mut self, req: Request, progress: &mut dyn FnMut(&str)) -> Result<Outcome> {
        self.session = Some(Session { request: req.clone(), variation: 0, shown: HashSet::new() });
        self.run(progress)
    }

    /// Scans, classifies, plans and self-reviews without touching anything.
    /// `Err(outcome)` means there is nothing to apply (with the reason).
    pub fn prepare(&mut self, progress: &mut dyn FnMut(&str)) -> Result<std::result::Result<Prepared, Outcome>> {
        let sess = self.session.clone().ok_or_else(|| Error::new("no session"))?;
        let req = sess.request.clone();
        progress("Taking attendance of your desktop...");
        let mut view = self.views.open()?;
        let info = view.info()?;
        let icons_movable = match (info.auto_arrange, req.auto_arrange) {
            (false, _) => true,
            (true, AutoArrangeChoice::Ask) => return Ok(Err(Outcome::NeedsAutoArrangeDecision)),
            (true, AutoArrangeChoice::TurnOffTemporarily) => true,
            (true, AutoArrangeChoice::LeaveOn) => false,
        };
        if !icons_movable && req.mode == Mode::Shortcuts {
            return Ok(Err(Outcome::NothingToDo("Auto arrange is on, so Windows decides where icons go. Shortcuts mode only moves icons, so there is nothing FOMD can do without turning it off.".into())));
        }
        let snap: Snapshot = scanner::scan(view.as_mut(), &self.paths, self.meta.as_ref(), progress)?;
        drop(view);
        progress("Judging your life choices...");
        let classes: Vec<_> = {
            let org = self.organizer();
            snap.items.iter().map(|it| org.classify(it)).collect()
        };
        let fs = self.fs.clone();
        let exists = |p: &Path| fs.exists(p);
        let is_dir = |p: &Path| fs.fingerprint(p).map(|f| f.is_dir).unwrap_or(false);
        let modified = |p: &Path| fs.fingerprint(p).map(|f| f.modified);
        let mut plan: Plan = plan::build(&plan::PlanInput {
            snapshot: &snap,
            classes: &classes,
            mode: req.mode,
            grouping: req.grouping,
            desktop_dir: &self.paths.user,
            exists: &exists,
            is_dir: &is_dir,
            now: crate::util::unix_now(),
            modified: &modified,
        });
        if !icons_movable {
            // keep file operations, skip icon arrangement
            for g in plan.groups.drain(..) {
                for i in g.items {
                    if let Some(p) = snap.items.iter().find(|x| x.parsing_name == i.key).and_then(|x| x.position) {
                        plan.fixed.push((i.key, p));
                    }
                }
            }
            for i in plan.pinned.drain(..) {
                if let Some(p) = snap.items.iter().find(|x| x.parsing_name == i.key).and_then(|x| x.position) {
                    plan.fixed.push((i.key, p));
                }
            }
        }
        if plan.is_empty() {
            return Ok(Err(Outcome::NothingToDo("Your desktop is already immaculate. Suspicious, but fine.".into())));
        }

        // ---- self-review, entirely before touching anything
        let positions: Vec<Point> = snap.view_items.iter().map(|v| v.position).collect();
        let grid = Grid::from_view(&snap.info, &positions);
        let wallpapers: Vec<RgbImage> = grid
            .monitors
            .iter()
            .enumerate()
            .map(|(i, g)| {
                let cm = crate::preview::canvas_map(g.monitor.full.width().max(1), g.monitor.full.height().max(1));
                // monitors were sorted primary-first; map back to the view's monitor index
                let vi = snap.info.monitors.iter().position(|m| *m == g.monitor).unwrap_or(i);
                self.wallpaper.wallpaper(vi, cm.dw.max(1) as usize, cm.dh.max(1) as usize)
            })
            .collect();
        let mut start = LayoutParams::strategy(sess.variation);
        if req.grouping == Grouping::Automatic {
            if plan.groups.len() > 6 {
                start.merge_small = 1;
            }
            if plan.usage_reliable {
                start.sort = layout::SortKey::Usage;
            }
        }
        if req.grouping == Grouping::Color {
            start.sort = layout::SortKey::Color;
        }
        let has_layout = !plan.arranged_keys().is_empty();
        let outcome: Option<ReviewOutcome> = if has_layout {
            let input = ReviewInput {
                grid: &grid,
                pinned: &plan.pinned,
                groups: &plan.groups,
                fixed: &plan.fixed,
                visuals: &plan.visuals,
                wallpapers: &wallpapers,
                avoid_fingerprints: &sess.shown,
            };
            let judge = self.judge();
            Some(review::run(&input, start, judge, progress))
        } else {
            None
        };
        let chosen_layout = match &outcome {
            Some(o) => match o.chosen() {
                Some(a) => a.layout.clone(),
                None => {
                    crate::diagnostics::log(&format!("no safe candidate: {:?}", o.attempts.iter().map(|a| a.error.clone()).collect::<Vec<_>>()));
                    return Ok(Err(Outcome::Cancelled("No arrangement passed the safety checks. Your desktop was not touched.".into())));
                }
            },
            None => None,
        };
        if let (Some(l), Some(s)) = (&chosen_layout, self.session.as_mut()) {
            s.shown.insert(l.fingerprint());
        }

        let info = snap.info.clone();
        Ok(Ok(Prepared { snap, plan, outcome, chosen_layout, grid, info, wallpapers }))
    }

    fn run(&mut self, progress: &mut dyn FnMut(&str)) -> Result<Outcome> {
        let Prepared { snap, plan, outcome, chosen_layout, grid, info, .. } = match self.prepare(progress)? {
            Ok(p) => p,
            Err(o) => return Ok(o),
        };
        let sess = self.session.clone().ok_or_else(|| Error::new("no session"))?;
        let req = sess.request.clone();
        let fs = self.fs.clone();
        // ---- apply as a transaction
        progress("Writing the recovery journal...");
        let original: Vec<SavedPosition> = snap.view_items.iter().map(|v| SavedPosition { key: v.parsing_name.clone(), pos: v.position }).collect();
        let store = self.store.clone();
        let mut txn = Transaction::begin(&store, fs.as_ref(), req.mode, self.paths.user.clone(), original)?;
        for d in &plan.create_dirs {
            txn.plan_create_dir(d.clone());
        }
        for (id, dst) in &plan.moves {
            txn.plan_move(snap.items[*id].path.clone().unwrap(), dst.clone());
        }
        for (id, _) in &plan.stages {
            txn.plan_stage(snap.items[*id].path.clone().unwrap());
        }
        if let Some(o) = &outcome {
            txn.journal.candidate_scores = o
                .attempts
                .iter()
                .map(|a| serde_json::json!({"params": a.params, "evaluation": a.evaluation, "error": a.error, "fingerprint": a.fingerprint}))
                .collect();
        }
        let mut warnings = txn.validate()?;
        let report = match txn.apply(progress) {
            Ok(r) => r,
            Err(e) => {
                self.restore_positions_from(&txn.journal);
                return Err(e);
            }
        };
        for (p, why) in &report.skipped {
            warnings.push(format!("{} was skipped ({why})", p.display()));
        }

        // ---- icon positions
        let mut applied: Vec<SavedPosition> = Vec::new();
        let mut aa_was_on = false;
        if let Some(layout) = chosen_layout {
            progress("Placing icons...");
            let expected: Vec<String> = layout.positions.iter().map(|(k, _)| k.clone()).collect();
            let gone: Vec<String> = txn.journal.ops.iter().filter(|o| o.status == crate::txn::OpStatus::Done && !o.src.as_os_str().is_empty()).map(|o| o.src.to_string_lossy().to_string()).collect();
            let still_here: Vec<String> = txn
                .journal
                .ops
                .iter()
                .filter(|o| o.status == crate::txn::OpStatus::Skipped && !o.src.as_os_str().is_empty())
                .map(|o| o.src.to_string_lossy().to_string())
                .collect();
            let result = (|| -> Result<Vec<(String, Point)>> {
                let mut view = self.views.open()?;
                wait_for_view(view.as_mut(), &expected, &gone, self.view_settle);
                // Items whose move was skipped stay put: re-plan around them if needed.
                let mut layout = layout.clone();
                if !still_here.is_empty() {
                    let mut fixed: Vec<Point> = plan.fixed.iter().map(|(_, p)| *p).collect();
                    for v in view.items()? {
                        if still_here.iter().any(|s| s.eq_ignore_ascii_case(&v.parsing_name)) {
                            fixed.push(v.position);
                        }
                    }
                    let keep: HashSet<&str> = expected.iter().map(|s| s.as_str()).collect();
                    let groups: Vec<layout::Group> = plan.groups.iter().map(|g| layout::Group { items: g.items.iter().filter(|i| keep.contains(i.key.as_str())).cloned().collect(), ..g.clone() }).collect();
                    layout = layout::generate(&layout::LayoutInput { grid: &grid, pinned: &plan.pinned, groups: &groups, fixed: &fixed }, &layout.params).map_err(|e| Error::new(e.to_string()))?;
                }
                if info.auto_arrange {
                    view.set_auto_arrange(false)?;
                }
                view.set_positions(&layout.positions)?;
                Ok(layout.positions.clone())
            })();
            match result {
                Ok(pos) => {
                    aa_was_on = info.auto_arrange;
                    applied = pos.into_iter().map(|(key, pos)| SavedPosition { key, pos }).collect();
                }
                Err(e) => {
                    warnings.push(format!("Icons could not be repositioned ({e}). Files were organized; icon positions are unchanged."));
                }
            }
        }
        let applied_any = !applied.is_empty();
        txn.mark_preview(applied, aa_was_on)?;

        // ---- summary
        let s = &plan.summary;
        let mut lines = Vec::new();
        if report.done > 0 || !s.folders_to_create.is_empty() {
            lines.push(format!("Moved {} item(s) into {} folder(s).", plan.moves.len().saturating_sub(report.skipped.len()), s.folders_to_create.len() + s.folders_reused.len()));
        }
        if !s.broken_shortcuts.is_empty() {
            lines.push(format!("Staged {} broken shortcut(s) for removal.", s.broken_shortcuts.len()));
        }
        if !s.duplicate_shortcuts.is_empty() {
            lines.push(format!("Staged {} duplicate shortcut(s) for removal.", s.duplicate_shortcuts.len()));
        }
        if s.grouped_icons > 0 && applied_any {
            lines.push(format!("Arranged {} icon(s) into {} group(s): {}.", s.grouped_icons, s.groups.len(), s.groups.join(", ")));
        }
        if snap.info.icons_hidden {
            warnings.push("Desktop icons are hidden (View → Show desktop icons). The arrangement applies once they are shown.".into());
        }
        let (verdict, remark, overall, attempts) = match &outcome {
            Some(o) => {
                let remark = match o.verdict {
                    Verdict::Approved(0) => None,
                    Verdict::Approved(_) => Some(format!("{} Fixed it on attempt {}.", review::REJECT_LINE, o.attempts.len())),
                    Verdict::BestOfRejected(_) => Some(review::FALLBACK_LINE.to_string()),
                    Verdict::NoSafeCandidate => None,
                };
                let overall = o.chosen().and_then(|a| a.evaluation.as_ref().map(|e| e.overall));
                (o.verdict.clone(), remark, overall, o.attempts.iter().map(|a| a.evaluation.as_ref().map(|e| e.overall)).collect())
            }
            None => (Verdict::Approved(0), None, None, vec![]),
        };
        crate::diagnostics::log(&format!("preview ready: verdict={verdict:?} attempts={attempts:?}"));
        Ok(Outcome::Preview(PreviewSummary { verdict, remark, lines, overall, attempts, warnings }))
    }

    // ------------------------------------------------------------ decisions

    /// "Looks good enough." Commits files and positions; keeps an undo snapshot.
    pub fn accept(&mut self) -> Result<String> {
        let j = self.store.load_active()?.ok_or_else(|| Error::new("nothing to accept"))?;
        let store = self.store.clone();
        let mut txn = Transaction::from_journal(j, &store, self.fs.as_ref());
        let r = txn.commit()?;
        self.session = None;
        let mut msg = "Accepted. Undo is available from \"Restore...\".".to_string();
        if r.recycled > 0 {
            msg.push_str(&format!(" {} staged shortcut(s) sent to the Recycle Bin.", r.recycled));
        }
        if !r.kept_in_staging.is_empty() {
            msg.push_str(&format!(" {} item(s) could not be recycled and were kept in {}.", r.kept_in_staging.len(), txn.journal.staging_dir.display()));
        }
        Ok(msg)
    }

    /// "Nope. Fuk off." / closing the window: restore everything exactly.
    pub fn cancel(&mut self) -> Result<RollbackReport> {
        self.session = None;
        self.rollback_active()
    }

    /// "Nope. Do it again.": restore, then try a different strategy.
    pub fn retry(&mut self, progress: &mut dyn FnMut(&str)) -> Result<Outcome> {
        progress("Putting everything back first...");
        let rep = self.rollback_active()?;
        if !rep.conflicts.is_empty() {
            self.session = None;
            return Err(Error::new(format!("Restored with {} conflict(s); not retrying. See the log.", rep.conflicts.len())));
        }
        if let Some(s) = self.session.as_mut() {
            s.variation += 1;
            s.request.auto_arrange = match s.request.auto_arrange {
                AutoArrangeChoice::Ask => AutoArrangeChoice::TurnOffTemporarily,
                c => c,
            };
        } else {
            return Err(Error::new("no previous request to retry"));
        }
        self.run(progress)
    }

    fn rollback_active(&mut self) -> Result<RollbackReport> {
        let Some(mut j) = self.store.load_active()? else {
            return Ok(RollbackReport::default());
        };
        let rep = rollback_journal(&mut j, &self.store, self.fs.as_ref());
        self.restore_positions_from(&j);
        Ok(rep)
    }

    fn restore_positions_from(&self, j: &Journal) {
        if j.original_positions.is_empty() {
            return;
        }
        match self.views.open() {
            Ok(mut v) => {
                let keys: Vec<String> = j.original_positions.iter().map(|p| p.key.clone()).collect();
                let restored_names: Vec<String> = j.ops.iter().filter(|o| !o.src.as_os_str().is_empty()).map(|o| o.dst.to_string_lossy().to_string()).collect();
                wait_for_view(v.as_mut(), &keys, &restored_names, self.view_settle);
                let pos: Vec<(String, Point)> = j.original_positions.iter().map(|p| (p.key.clone(), p.pos)).collect();
                if let Err(e) = v.set_positions(&pos) {
                    crate::diagnostics::log(&format!("could not restore icon positions: {e}"));
                }
                if j.auto_arrange_was_on {
                    let _ = v.set_auto_arrange(true);
                }
            }
            Err(e) => crate::diagnostics::log(&format!("could not open desktop view to restore positions: {e}")),
        }
    }

    // ------------------------------------------------------------ undo / recovery

    /// Undo the most recent accepted organization.
    pub fn undo_last(&mut self) -> Result<Option<RollbackReport>> {
        let Some(mut j) = self.store.last_committed() else {
            return Ok(None);
        };
        let rep = rollback_journal(&mut j, &self.store, self.fs.as_ref());
        self.restore_positions_from(&j);
        Ok(Some(rep))
    }

    pub fn can_undo(&self) -> bool {
        self.store.last_committed().is_some()
    }

    /// Run at startup: finishes or rolls back an interrupted transaction.
    pub fn recover(&mut self) -> Result<Option<String>> {
        match recovery::recover(&self.store, self.fs.as_ref())? {
            Recovery::Nothing => Ok(None),
            Recovery::CommitFinished { .. } => Ok(Some("FOMD finished applying an arrangement you had accepted before it was interrupted.".into())),
            Recovery::RolledBack { journal, report } => {
                self.restore_positions_from(&journal);
                let mut msg = format!("FOMD was interrupted during a preview, so the original desktop was restored ({} item(s) moved back).", report.restored);
                if !report.conflicts.is_empty() {
                    msg.push_str(&format!(" {} conflict(s) were found; both versions were kept where possible.", report.conflicts.len()));
                }
                Ok(Some(msg))
            }
        }
    }
}

/// Waits until Explorer's view reflects file changes (new keys present, removed keys gone).
fn wait_for_view(view: &mut dyn crate::shell::DesktopView, expected: &[String], gone: &[String], timeout: Duration) {
    let start = Instant::now();
    loop {
        if let Ok(items) = view.items() {
            let names: HashSet<String> = items.iter().map(|i| i.parsing_name.to_lowercase()).collect();
            let ok_new = expected.iter().all(|k| names.contains(&k.to_lowercase()));
            let ok_gone = gone.iter().all(|k| !names.contains(&k.to_lowercase()));
            if ok_new && ok_gone {
                return;
            }
        }
        if start.elapsed() > timeout {
            crate::diagnostics::log("desktop view did not settle in time; continuing");
            return;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}
