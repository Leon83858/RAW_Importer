//! Import session: the single authority for the state of one import window.
//!
//! Drives the [`crate::state`] machine through scan → preview → import, runs
//! the import on a background thread, keeps a progress snapshot, writes the
//! recovery journal and the history. The GUI only calls these methods and
//! renders [`SessionSnapshot`]s; it never decides on its own that an import
//! has finished (master prompt §6).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::copier::CopyOptions;
use crate::engine::{
    planned_dir, record_import_history, run_import_with_history, EngineEvent, ImportJob,
    ImportSessionContext, Outcome, RunEnd, RunSummary,
};
use crate::error::{CoreError, ErrorCode};
use crate::history::HistoryStore;
use crate::journal::{Journal, JournalEvent};
use crate::metadata::resolve_date;
use crate::metadata::FileTimes;
use crate::paths::{self, PathIssue};
use crate::scanner::{self, ScanOptions, ScannedFile};
use crate::settings::Settings;
use crate::state::{transition, Command, Control, ImportState};

/// Minimum interval between two progress notifications to the GUI.
pub const NOTIFY_INTERVAL: Duration = Duration::from_millis(100);

/// Where the session keeps its persistent data (OS-specific app data dir).
#[derive(Debug, Clone)]
pub struct SessionPaths {
    pub history_db: PathBuf,
    pub journal: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[cfg_attr(feature = "typescript", ts(export))]
pub struct PreviewFile {
    pub source: PathBuf,
    /// Planned destination directory relative to the destination root;
    /// `None` if no date could be determined (file will fail, not guess).
    pub relative_destination: Option<PathBuf>,
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub size: u64,
    /// `true` if the date came from a fallback source of the policy.
    pub date_fallback: bool,
    pub date_source: Option<crate::metadata::DateSource>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[cfg_attr(feature = "typescript", ts(export))]
pub struct ScanPreview {
    pub files: Vec<PreviewFile>,
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub total_bytes: u64,
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub filtered_out: u64,
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub hidden_skipped: u64,
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub symlinks_skipped: u64,
    pub unreadable: Vec<PathIssue>,
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub missing_date_count: u64,
    pub destination_will_be_created: bool,
}

/// Which part of the scan is running. Listing walks the source folder (the
/// total is unknown up front); reading dates resolves the capture date of
/// every matched file (EXIF), so its total is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[cfg_attr(feature = "typescript", ts(export))]
pub enum ScanPhase {
    Listing,
    ReadingDates,
}

/// Live scan progress for the GUI (at most every [`NOTIFY_INTERVAL`], plus
/// one report at the start of each phase and one at the end).
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[cfg_attr(feature = "typescript", ts(export))]
pub struct ScanStatus {
    pub phase: ScanPhase,
    /// Folder entries looked at so far (files, folders, links).
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub entries_seen: u64,
    /// Files that match the selected formats.
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub files_found: u64,
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub dates_done: u64,
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub dates_total: u64,
}

/// Rate-limits scan reports: always passes the first report of a phase and
/// forced reports, otherwise at most one per [`NOTIFY_INTERVAL`].
struct ScanReporter<F: FnMut(ScanStatus)> {
    emit: F,
    last: Option<Instant>,
}

impl<F: FnMut(ScanStatus)> ScanReporter<F> {
    fn report(&mut self, status: ScanStatus, force: bool) {
        let due = self.last.is_none_or(|t| t.elapsed() >= NOTIFY_INTERVAL);
        if force || due {
            self.last = Some(Instant::now());
            (self.emit)(status);
        }
    }
}

/// Live progress. Speeds and ETA are averages over the whole run so far
/// (honest, no smoothing tricks); `None` until enough data exists.
#[derive(Debug, Clone, Default, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[cfg_attr(feature = "typescript", ts(export))]
pub struct Progress {
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub files_total: u64,
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub files_done: u64,
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub imported: u64,
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub skipped: u64,
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub failed: u64,
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub bytes_total: u64,
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub bytes_done: u64,
    pub current_file: Option<PathBuf>,
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub elapsed_ms: u64,
    #[cfg_attr(feature = "typescript", ts(type = "number | null"))]
    pub bytes_per_second: Option<u64>,
    #[cfg_attr(feature = "typescript", ts(type = "number | null"))]
    pub eta_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[cfg_attr(feature = "typescript", ts(export))]
pub struct FailedFile {
    pub source: PathBuf,
    pub code: ErrorCode,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[cfg_attr(feature = "typescript", ts(export))]
pub struct ImportResult {
    pub session_id: String,
    pub end: RunEnd,
    pub progress: Progress,
    pub failures: Vec<FailedFile>,
    /// Set if the import ran but its history record could not be written.
    pub history_error: Option<String>,
    /// Set if any recovery-journal event could not be persisted.
    pub journal_error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[cfg_attr(feature = "typescript", ts(export))]
pub struct SessionSnapshot {
    /// Strictly increasing per session object. Events and command replies
    /// travel on different channels; the GUI keeps only the highest `seq`.
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub seq: u64,
    pub state: ImportState,
    pub session_id: Option<String>,
    pub progress: Option<Progress>,
    pub result: Option<ImportResult>,
    /// User-facing reason for `Failed`.
    pub error: Option<SessionError>,
}

/// Error returned to the GUI: stable code + diagnostic text + path issues.
#[derive(Debug, Clone, Serialize, thiserror::Error)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[cfg_attr(feature = "typescript", ts(export))]
#[error("{code:?}: {message}")]
pub struct SessionError {
    pub code: ErrorCode,
    pub message: String,
    pub issues: Vec<PathIssue>,
}

impl SessionError {
    fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        SessionError {
            code,
            message: message.into(),
            issues: Vec::new(),
        }
    }
}

impl From<CoreError> for SessionError {
    fn from(e: CoreError) -> Self {
        SessionError::new(e.code(), e.to_string())
    }
}

struct Prepared {
    settings: Settings,
    source: PathBuf,
    destination: PathBuf,
    files: Vec<ScannedFile>,
}

struct Tracker {
    progress: Progress,
    started: Instant,
    in_flight: usize,
}

impl Tracker {
    fn refresh_rates(&mut self) {
        let elapsed = self.started.elapsed();
        self.progress.elapsed_ms = elapsed.as_millis() as u64;
        let secs = elapsed.as_secs_f64();
        if secs >= 0.5 && self.progress.bytes_done > 0 {
            let bps = self.progress.bytes_done as f64 / secs;
            self.progress.bytes_per_second = Some(bps as u64);
            let remaining = self
                .progress
                .bytes_total
                .saturating_sub(self.progress.bytes_done);
            self.progress.eta_ms = Some(((remaining as f64 / bps) * 1000.0) as u64);
        }
    }
}

struct Inner {
    state: ImportState,
    session_id: Option<String>,
    prepared: Option<Prepared>,
    tracker: Option<Tracker>,
    result: Option<ImportResult>,
    error: Option<SessionError>,
    last_notify: Option<Instant>,
}

struct Shared {
    paths: SessionPaths,
    seq: std::sync::atomic::AtomicU64,
    inner: Mutex<Inner>,
    control: Mutex<Arc<Control>>,
}

/// Cheap to clone; all clones refer to the same session.
#[derive(Clone)]
pub struct ImportSession {
    shared: Arc<Shared>,
}

type Notify = Arc<dyn Fn(SessionSnapshot) + Send + Sync>;

struct JournalEventSink<'a> {
    journal: &'a Journal,
    session_id: &'a str,
    control: &'a Control,
    errors: &'a Mutex<Vec<String>>,
    start_failed: &'a AtomicBool,
}

impl JournalEventSink<'_> {
    fn record(&self, event: &EngineEvent) {
        let append_error = match event {
            EngineEvent::CopyStarted {
                source,
                destination,
                ..
            } => self
                .journal
                .append(&JournalEvent::FileStarted {
                    session_id: self.session_id.to_owned(),
                    source_path: source.clone(),
                    destination_path: destination.clone(),
                })
                .err()
                .map(|error| {
                    tracing::error!(error = %error, "journal write failed");
                    self.start_failed.store(true, Ordering::SeqCst);
                    self.control.cancel();
                    format!("file start: {error}")
                }),
            EngineEvent::FileFinished { result, .. }
                if matches!(
                    &result.outcome,
                    Outcome::Imported { .. } | Outcome::Skipped { .. }
                ) =>
            {
                self.journal
                    .append(&JournalEvent::FileFinished {
                        session_id: self.session_id.to_owned(),
                        source_path: result.source.clone(),
                    })
                    .err()
                    .map(|error| {
                        tracing::error!(error = %error, "journal write failed");
                        format!("file finish: {error}")
                    })
            }
            _ => None,
        };
        if let Some(error) = append_error {
            self.errors
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(error);
        }
    }
}

impl ImportSession {
    pub fn new(paths: SessionPaths) -> Self {
        ImportSession {
            shared: Arc::new(Shared {
                paths,
                seq: std::sync::atomic::AtomicU64::new(0),
                inner: Mutex::new(Inner {
                    state: ImportState::Idle,
                    session_id: None,
                    prepared: None,
                    tracker: None,
                    result: None,
                    error: None,
                    last_notify: None,
                }),
                control: Mutex::new(Control::new()),
            }),
        }
    }

    /// Reconciles journal terminal states with committed history after a crash.
    pub fn reconcile_startup(paths: &SessionPaths) -> Result<usize, SessionError> {
        let history = HistoryStore::open(&paths.history_db).map_err(|error| {
            SessionError::new(ErrorCode::Io, format!("history database: {error}"))
        })?;
        let terminal_sessions = history.terminal_session_statuses().map_err(|error| {
            SessionError::new(ErrorCode::Io, format!("history database: {error}"))
        })?;
        let journal = Journal::open(&paths.journal).map_err(|error| {
            SessionError::new(ErrorCode::Io, format!("recovery journal: {error}"))
        })?;
        journal
            .reconcile_terminal_sessions(&terminal_sessions)
            .map_err(|error| {
                SessionError::new(
                    ErrorCode::Io,
                    format!("recovery journal reconciliation: {error}"),
                )
            })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.shared.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn control(&self) -> Arc<Control> {
        self.shared
            .control
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn step(inner: &mut Inner, cmd: Command) -> Result<(), SessionError> {
        inner.state = transition(inner.state, cmd)?;
        Ok(())
    }

    pub fn snapshot(&self) -> SessionSnapshot {
        snapshot_of(&self.shared, &self.lock())
    }

    /// Validates the paths, scans the source and plans every destination.
    /// Blocking; call from a worker thread. Cancellable via [`Self::cancel`].
    pub fn scan(
        &self,
        source: &Path,
        destination: &Path,
        settings: Settings,
    ) -> Result<ScanPreview, SessionError> {
        self.scan_with_progress(source, destination, settings, |_| {})
    }

    /// Like [`Self::scan`], but reports [`ScanStatus`] while it runs so the
    /// GUI can show that a long scan is still making progress.
    pub fn scan_with_progress(
        &self,
        source: &Path,
        destination: &Path,
        settings: Settings,
        on_progress: impl FnMut(ScanStatus),
    ) -> Result<ScanPreview, SessionError> {
        let mut reporter = ScanReporter {
            emit: on_progress,
            last: None,
        };
        // Validation happens before the state changes: invalid input is not
        // a failed scan.
        let validated = paths::validate(source, destination).map_err(|issues| SessionError {
            code: issues.first().map(|i| i.code).unwrap_or(ErrorCode::Io),
            message: "path validation failed".into(),
            issues,
        })?;
        if settings.formats.is_empty() {
            return Err(SessionError::new(
                ErrorCode::InvalidExtension,
                "no file format selected",
            ));
        }

        let control = Control::new();
        {
            let mut inner = self.lock();
            Self::step(&mut inner, Command::StartScan)?;
            *self
                .shared
                .control
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = control.clone();
            inner.prepared = None;
            inner.session_id = None;
            inner.tracker = None;
            inner.result = None;
            inner.error = None;
        }

        reporter.report(
            ScanStatus {
                phase: ScanPhase::Listing,
                entries_seen: 0,
                files_found: 0,
                dates_done: 0,
                dates_total: 0,
            },
            true,
        );
        let scan = scanner::scan(
            &validated.source,
            &settings.formats.matcher(),
            ScanOptions::default(),
            &control,
            |p| {
                reporter.report(
                    ScanStatus {
                        phase: ScanPhase::Listing,
                        entries_seen: p.entries_seen,
                        files_found: p.files_matched,
                        dates_done: 0,
                        dates_total: 0,
                    },
                    false,
                )
            },
        );
        let scan = match scan {
            Ok(s) => s,
            Err(CoreError::Cancelled) => {
                let mut inner = self.lock();
                // cancel() already moved Scanning -> Cancelling.
                let _ = Self::step(&mut inner, Command::CancelReached);
                return Err(SessionError::new(ErrorCode::Cancelled, "scan cancelled"));
            }
            Err(e) => {
                let err = SessionError::from(e);
                let mut inner = self.lock();
                let _ = Self::step(&mut inner, Command::Fail);
                inner.error = Some(err.clone());
                return Err(err);
            }
        };

        let entries_seen = scan.entries_seen;
        let dates_total = scan.files.len() as u64;
        let status = |dates_done: u64| ScanStatus {
            phase: ScanPhase::ReadingDates,
            entries_seen,
            files_found: dates_total,
            dates_done,
            dates_total,
        };
        reporter.report(status(0), true);

        let mut missing_date_count = 0;
        let mut files: Vec<PreviewFile> = Vec::with_capacity(scan.files.len());
        for (index, file) in scan.files.iter().enumerate() {
            // Reading EXIF can take a while on slow cards: stay cancellable.
            if control.is_cancelled() {
                let mut inner = self.lock();
                let _ = Self::step(&mut inner, Command::CancelReached);
                return Err(SessionError::new(ErrorCode::Cancelled, "scan cancelled"));
            }
            files.push({
                let date = resolve_date(
                    &file.path,
                    FileTimes {
                        modified: file.modified,
                        created: file.created,
                    },
                    &settings.date_policy,
                );
                if date.is_none() {
                    missing_date_count += 1;
                }
                let relative_destination = planned_dir(
                    file,
                    Path::new(""),
                    &settings.structure,
                    &settings.date_policy,
                )
                .ok();
                PreviewFile {
                    source: file.path.clone(),
                    relative_destination,
                    size: file.size,
                    date_fallback: date.as_ref().map(|d| d.fell_back).unwrap_or(true),
                    date_source: date.map(|d| d.source),
                }
            });
            reporter.report(status(index as u64 + 1), false);
        }
        reporter.report(status(dates_total), true);

        let preview = ScanPreview {
            files,
            total_bytes: scan.total_bytes,
            filtered_out: scan.filtered_out,
            hidden_skipped: scan.hidden_skipped,
            symlinks_skipped: scan.symlinks_skipped,
            unreadable: scan
                .unreadable
                .iter()
                .map(|s| PathIssue {
                    code: s.code,
                    path: s.path.clone(),
                })
                .collect(),
            missing_date_count,
            destination_will_be_created: validated.destination_will_be_created,
        };

        let mut inner = self.lock();
        if inner.state == ImportState::Cancelling {
            let _ = Self::step(&mut inner, Command::CancelReached);
            return Err(SessionError::new(ErrorCode::Cancelled, "scan cancelled"));
        }
        Self::step(&mut inner, Command::ScanFinished)?;
        Self::step(&mut inner, Command::BuildPreview)?;
        inner.prepared = Some(Prepared {
            settings,
            source: validated.source,
            destination: validated.destination,
            files: scan.files,
        });
        Ok(preview)
    }

    /// Starts the import of the current preview on a background thread.
    /// Only possible in `PreviewReady` (no duplicate execution).
    pub fn start_import(
        &self,
        notify: impl Fn(SessionSnapshot) + Send + Sync + 'static,
    ) -> Result<String, SessionError> {
        let notify: Notify = Arc::new(notify);
        let control = Control::new();
        let (prepared, session_id) = {
            let mut inner = self.lock();
            Self::step(&mut inner, Command::StartImport)?;
            let prepared = inner
                .prepared
                .take()
                .expect("PreviewReady always holds a prepared scan");
            *self
                .shared
                .control
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = control.clone();
            let total: u64 = prepared.files.iter().map(|f| f.size).sum();
            inner.tracker = Some(Tracker {
                progress: Progress {
                    files_total: prepared.files.len() as u64,
                    bytes_total: total,
                    ..Default::default()
                },
                started: Instant::now(),
                in_flight: 0,
            });
            inner.result = None;
            inner.error = None;
            let session_id = new_session_id();
            inner.session_id = Some(session_id.clone());
            (prepared, session_id)
        };

        let session = self.clone();
        let id = session_id.clone();
        std::thread::Builder::new()
            .name("raw-importer-import".into())
            .spawn(move || session.run(prepared, id, control, notify))
            .map_err(|e| {
                SessionError::new(ErrorCode::Io, format!("could not start worker: {e}"))
            })?;
        Ok(session_id)
    }

    fn run(&self, prepared: Prepared, session_id: String, control: Arc<Control>, notify: Notify) {
        let started_at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let session_tag: String = session_id.chars().rev().take(8).collect();

        let opened = (|| -> Result<(HistoryStore, Journal), SessionError> {
            std::fs::create_dir_all(&prepared.destination)
                .map_err(|e| SessionError::from(CoreError::io(&prepared.destination, e)))?;
            for p in [&self.shared.paths.history_db, &self.shared.paths.journal] {
                if let Some(dir) = p.parent() {
                    std::fs::create_dir_all(dir)
                        .map_err(|e| SessionError::from(CoreError::io(dir, e)))?;
                }
            }
            let history = HistoryStore::open(&self.shared.paths.history_db)
                .map_err(|e| SessionError::new(ErrorCode::Io, format!("history database: {e}")))?;
            let journal = Journal::open(&self.shared.paths.journal)
                .map_err(|e| SessionError::new(ErrorCode::Io, format!("recovery journal: {e}")))?;
            journal
                .append(&JournalEvent::SessionStarted {
                    session_id: session_id.clone(),
                    session_tag: session_tag.clone(),
                    destination_root: prepared.destination.clone(),
                    started_at: started_at.clone(),
                })
                .map_err(|e| SessionError::new(ErrorCode::Io, format!("recovery journal: {e}")))?;
            Ok((history, journal))
        })();

        let (mut history, journal) = match opened {
            Ok(v) => v,
            Err(err) => {
                let snap = {
                    let mut inner = self.lock();
                    let _ = Self::step(&mut inner, Command::Fail);
                    inner.error = Some(err);
                    snapshot_of(&self.shared, &inner)
                };
                notify(snap);
                return;
            }
        };

        {
            let mut inner = self.lock();
            if inner.state == ImportState::Cancelling {
                // Cancelled while preparing: nothing was copied.
                let _ = Self::step(&mut inner, Command::CancelReached);
                if let Err(e) = Self::finish_journal(&journal, &session_id, "cancelled") {
                    tracing::error!(error = %e, "journal write failed");
                    inner.error = Some(SessionError::new(
                        ErrorCode::Io,
                        format!("recovery journal could not be saved: {e}"),
                    ));
                }
                let snap = snapshot_of(&self.shared, &inner);
                drop(inner);
                notify(snap);
                return;
            }
            let _ = Self::step(&mut inner, Command::ImportPrepared);
        }
        notify(self.snapshot());

        let job = ImportJob {
            destination_root: prepared.destination.clone(),
            files: prepared.files,
            structure: prepared.settings.structure,
            date_policy: prepared.settings.date_policy.clone(),
            duplicate_settings: prepared.settings.duplicates.clone(),
            conflict: prepared.settings.conflict,
            copy: CopyOptions {
                session_tag: session_tag.clone(),
                ..CopyOptions::default()
            },
            parallelism: prepared.settings.parallelism,
        };
        let context = ImportSessionContext {
            session_id: session_id.clone(),
            source_root: prepared.source.clone(),
            started_at,
        };

        let journal_errors = Mutex::new(Vec::new());
        let journal_start_failed = AtomicBool::new(false);
        let journal_sink = JournalEventSink {
            journal: &journal,
            session_id: &session_id,
            control: &control,
            errors: &journal_errors,
            start_failed: &journal_start_failed,
        };
        let observer = |event: EngineEvent| {
            journal_sink.record(&event);
            if let Some(snap) = self.apply_event(&event) {
                notify(snap);
            }
        };

        // File transfer only; history is persisted separately once every
        // file has been accounted for (see `record_import_history` below).
        let copy_outcome = run_import_with_history(&job, &mut history, &control, &observer);

        let mut summary = match copy_outcome {
            Ok(summary) => summary,
            Err(other) => {
                // Preflight (content-duplicate lookup) failed before any
                // file was touched: nothing to finalize, fail directly.
                let snap = {
                    let mut inner = self.lock();
                    let _ = Self::step(&mut inner, Command::Fail);
                    let mut message = other.to_string();
                    if let Err(e) = Self::finish_journal(&journal, &session_id, "failed") {
                        tracing::error!(error = %e, "journal write failed");
                        message.push_str(&format!("; recovery journal could not be saved: {e}"));
                    }
                    inner.error = Some(SessionError::new(ErrorCode::Io, message));
                    snapshot_of(&self.shared, &inner)
                };
                notify(snap);
                return;
            }
        };
        // Every file has been transferred (imported, skipped, failed, or
        // left `NotProcessed` by a cancellation). Enter `Finalizing` before
        // persisting results: this is what makes the GUI show a distinct
        // "finishing up" state instead of appearing stuck once byte
        // progress reaches 100 % while history/journal writes are still
        // in flight.
        {
            let mut inner = self.lock();
            if inner.state == ImportState::Cancelling {
                summary.end = RunEnd::Cancelled;
            } else if journal_start_failed.load(Ordering::SeqCst) {
                summary.end = RunEnd::CompletedWithErrors;
            }
            if inner.state == ImportState::Paused {
                // All files finished while paused (last ones were in flight).
                let _ = Self::step(&mut inner, Command::Resume);
            }
            if summary.end == RunEnd::Cancelled && inner.state != ImportState::Cancelling {
                let _ = Self::step(&mut inner, Command::Cancel);
            }
            let _ = Self::step(&mut inner, Command::Finalize);
            // The last finished file is no longer "current" once nothing is
            // actively copying.
            if let Some(tracker) = inner.tracker.as_mut() {
                tracker.progress.current_file = None;
            }
        }
        notify(self.snapshot());

        let mut journal_error = {
            let errors = journal_errors.lock().unwrap_or_else(|e| e.into_inner());
            (!errors.is_empty()).then(|| errors.join("; "))
        };
        let mut history_summary = summary.clone();
        if journal_error.is_some() && history_summary.end == RunEnd::Completed {
            history_summary.end = RunEnd::CompletedWithErrors;
        }
        let mut history_error =
            record_import_history(&mut history, &job, &context, &history_summary)
                .err()
                .map(|source| format!("history could not be saved: {source}"));

        let snap = {
            let mut inner = self.lock();
            let progress = finish_progress(inner.tracker.as_mut(), &summary);
            let mut cmd = finish_command(
                summary.end,
                history_error.is_some() || journal_error.is_some(),
            );
            let status = match cmd {
                Command::CancelReached => "cancelled",
                Command::Finish { with_errors: false } => "completed",
                Command::Finish { with_errors: true } => "completed_with_errors",
                _ => "failed",
            };
            if let Err(e) = Self::finish_journal(&journal, &session_id, status) {
                tracing::error!(error = %e, "journal write failed");
                let message = format!("recovery journal could not be saved: {e}");
                journal_error = Some(match journal_error {
                    Some(previous) => format!("{previous}; {message}"),
                    None => message,
                });
                if history_error.is_none() && summary.end == RunEnd::Completed {
                    if let Err(e) =
                        history.update_session_status(&session_id, "completed_with_errors")
                    {
                        tracing::error!(error = %e, "history status update failed");
                        history_error = Some(format!(
                            "history status could not be updated after journal failure: {e}"
                        ));
                    }
                }
                cmd = finish_command(summary.end, true);
            }
            if let Err(e) = Self::step(&mut inner, cmd) {
                tracing::error!(error = %e, "unexpected end transition");
                let _ = Self::step(&mut inner, Command::Fail);
            }
            let end = match inner.state {
                ImportState::CompletedWithErrors => RunEnd::CompletedWithErrors,
                ImportState::Cancelled => RunEnd::Cancelled,
                _ => summary.end,
            };
            inner.result = Some(ImportResult {
                session_id: session_id.clone(),
                end,
                progress,
                failures: failures_of(&summary),
                history_error: history_error.clone(),
                journal_error: journal_error.clone(),
            });
            snapshot_of(&self.shared, &inner)
        };
        notify(snap);
    }

    fn finish_journal(
        journal: &Journal,
        session_id: &str,
        status: &str,
    ) -> Result<(), crate::journal::JournalError> {
        journal.append(&JournalEvent::SessionFinished {
            session_id: session_id.to_string(),
            status: status.to_string(),
            ended_at: chrono::Utc::now().to_rfc3339(),
        })
    }

    /// Updates progress; returns a snapshot if the GUI should be notified now.
    fn apply_event(&self, event: &EngineEvent) -> Option<SessionSnapshot> {
        let mut inner = self.lock();
        let mut force = false;
        if matches!(event, EngineEvent::FileStarted { .. }) && inner.state == ImportState::Paused {
            // A worker had already passed the pause check when the pause was
            // requested: the run is not at a safe boundary yet.
            let _ = Self::step(&mut inner, Command::Pause);
            force = true;
        }
        let pausing = inner.state == ImportState::Pausing;
        let tracker = inner.tracker.as_mut()?;
        match event {
            EngineEvent::FileStarted { source, .. } => {
                tracker.in_flight += 1;
                tracker.progress.current_file = Some(source.clone());
            }
            EngineEvent::CopyStarted { .. } => {}
            EngineEvent::Bytes { delta } => tracker.progress.bytes_done += delta,
            EngineEvent::FileFinished { result, .. } => {
                tracker.in_flight = tracker.in_flight.saturating_sub(1);
                let p = &mut tracker.progress;
                match &result.outcome {
                    Outcome::Imported { .. } => {
                        p.imported += 1;
                        p.files_done += 1;
                    }
                    Outcome::Skipped { .. } => {
                        p.skipped += 1;
                        p.files_done += 1;
                        // Skipped bytes count as handled for ETA purposes.
                        p.bytes_done += result.file_size;
                    }
                    Outcome::Failed { .. } => {
                        p.failed += 1;
                        p.files_done += 1;
                    }
                    Outcome::NotProcessed => {}
                }
                force = true;
            }
        }
        tracker.refresh_rates();
        let reached_pause = pausing && tracker.in_flight == 0;
        if reached_pause {
            let _ = Self::step(&mut inner, Command::PauseReached);
            force = true;
        }
        let now = Instant::now();
        let due = inner
            .last_notify
            .map(|t| now.duration_since(t) >= NOTIFY_INTERVAL)
            .unwrap_or(true);
        if force || due {
            inner.last_notify = Some(now);
            Some(snapshot_of(&self.shared, &inner))
        } else {
            None
        }
    }

    /// Stops starting new files; files in progress finish (safe boundary).
    /// The state is `Pausing` until no file is in flight, then `Paused`.
    pub fn pause(&self) -> Result<SessionSnapshot, SessionError> {
        {
            let mut inner = self.lock();
            Self::step(&mut inner, Command::Pause)?;
        }
        // Lock order is always Control before Inner (workers report events
        // while holding neither), so the flag is set without holding Inner.
        self.control().set_paused(true);
        let mut inner = self.lock();
        let idle = inner
            .tracker
            .as_ref()
            .map(|t| t.in_flight == 0)
            .unwrap_or(true);
        if inner.state == ImportState::Pausing && idle {
            Self::step(&mut inner, Command::PauseReached)?;
        }
        Ok(snapshot_of(&self.shared, &inner))
    }

    pub fn resume(&self) -> Result<SessionSnapshot, SessionError> {
        {
            let mut inner = self.lock();
            Self::step(&mut inner, Command::Resume)?;
        }
        self.control().set_paused(false);
        Ok(self.snapshot())
    }

    /// Requests cancellation of a running scan or import. The copy in
    /// progress stops at the next chunk; its temp file is removed.
    pub fn cancel(&self) -> Result<SessionSnapshot, SessionError> {
        {
            let mut inner = self.lock();
            Self::step(&mut inner, Command::Cancel)?;
        }
        self.control().cancel();
        Ok(self.snapshot())
    }

    /// Returns to `Idle` after a finished, cancelled or failed run.
    pub fn reset(&self) -> Result<SessionSnapshot, SessionError> {
        let mut inner = self.lock();
        Self::step(&mut inner, Command::Reset)?;
        inner.session_id = None;
        inner.prepared = None;
        inner.tracker = None;
        inner.result = None;
        inner.error = None;
        Ok(snapshot_of(&self.shared, &inner))
    }
}

fn snapshot_of(shared: &Shared, inner: &Inner) -> SessionSnapshot {
    SessionSnapshot {
        // Taken while `inner` is locked, so seq order equals state order.
        seq: shared.seq.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1,
        state: inner.state,
        session_id: inner.session_id.clone(),
        progress: inner.tracker.as_ref().map(|t| t.progress.clone()),
        result: inner.result.clone(),
        error: inner.error.clone(),
    }
}

/// Decides the terminal command once history and journal persistence have
/// been attempted. A persistence failure always downgrades a clean run to
/// `CompletedWithErrors` instead of silently reporting `Completed`.
fn finish_command(end: RunEnd, persistence_failed: bool) -> Command {
    match end {
        RunEnd::Cancelled => Command::CancelReached,
        RunEnd::CompletedWithErrors => Command::Finish { with_errors: true },
        RunEnd::Completed if persistence_failed => Command::Finish { with_errors: true },
        RunEnd::Completed => Command::Finish { with_errors: false },
    }
}

fn finish_progress(tracker: Option<&mut Tracker>, summary: &RunSummary) -> Progress {
    let c = &summary.counters;
    let mut p = tracker
        .map(|t| {
            t.refresh_rates();
            t.progress.clone()
        })
        .unwrap_or_default();
    // The summary is authoritative for the final numbers.
    p.files_total = c.total as u64;
    p.imported = c.imported as u64;
    p.skipped = c.skipped as u64;
    p.failed = c.failed as u64;
    p.files_done = (c.imported + c.skipped + c.failed) as u64;
    p.bytes_total = c.bytes_total;
    p.current_file = None;
    p.eta_ms = None;
    p
}

fn failures_of(summary: &RunSummary) -> Vec<FailedFile> {
    summary
        .results
        .iter()
        .filter_map(|r| match &r.outcome {
            Outcome::Failed { code, detail } => Some(FailedFile {
                source: r.source.clone(),
                code: *code,
                detail: detail.clone(),
            }),
            _ => None,
        })
        .collect()
}

fn new_session_id() -> String {
    let now = chrono::Utc::now();
    let nanos = now.timestamp_nanos_opt().unwrap_or_default() as u128;
    format!(
        "{}-{:08x}",
        now.format("%Y%m%dT%H%M%S"),
        (nanos ^ ((std::process::id() as u128) << 32)) as u32
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Parallelism;
    use crate::history::{HistoryFile, HistorySession};
    use crate::journal::JournalOutput;
    use std::io::{self, Write};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc;
    use tempfile::tempdir;

    fn new_test_session(dir: &Path) -> ImportSession {
        ImportSession::new(SessionPaths {
            history_db: dir.join("history.sqlite"),
            journal: dir.join("journal.jsonl"),
        })
    }

    /// `.arw` so the default `Settings` (legacy RAW-only selection) matches
    /// every file without extra setup.
    fn write_files(dir: &Path, count: usize, bytes_each: usize) {
        std::fs::create_dir_all(dir).unwrap();
        for i in 0..count {
            let path = dir.join(format!("f{i:04}.arw"));
            std::fs::write(&path, vec![0xABu8; bytes_each.max(1)]).unwrap();
        }
    }

    /// Drains snapshots until a terminal state arrives. A generous timeout
    /// turns a regression that leaves the session stuck (the exact failure
    /// mode this patch fixes) into a clear test failure instead of a hang.
    fn collect_until_terminal(rx: &mpsc::Receiver<SessionSnapshot>) -> Vec<SessionSnapshot> {
        let mut snapshots = Vec::new();
        loop {
            match rx.recv_timeout(Duration::from_secs(10)) {
                Ok(snap) => {
                    let terminal = snap.state.is_terminal();
                    snapshots.push(snap);
                    if terminal {
                        return snapshots;
                    }
                }
                Err(_) => panic!(
                    "session did not reach a terminal state within 10s; last snapshots: {snapshots:?}"
                ),
            }
        }
    }

    struct FailsOnSync {
        fail_at: usize,
        calls: AtomicUsize,
    }

    impl Write for FailsOnSync {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl JournalOutput for FailsOnSync {
        fn sync_data(&self) -> io::Result<()> {
            let call = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
            if call == self.fail_at {
                Err(io::Error::other("injected journal sync failure"))
            } else {
                Ok(())
            }
        }
    }

    #[test]
    fn startup_reconciles_committed_history_and_keeps_failed_files_recoverable() {
        let temp = tempdir().unwrap();
        let paths = SessionPaths {
            history_db: temp.path().join("history.sqlite"),
            journal: temp.path().join("journal.jsonl"),
        };
        let root = temp.path().join("destination");
        let mut history = HistoryStore::open(&paths.history_db).unwrap();
        let imported_source = temp.path().join("source/imported.arw");
        let imported_destination = root.join("imported.arw");
        history
            .record_session(
                &HistorySession {
                    session_id: "history-before-journal-finish".into(),
                    started_at: "2026-11-08T10:00:00Z".into(),
                    ended_at: Some("2026-11-08T10:01:00Z".into()),
                    source_path: temp.path().join("source"),
                    destination_path: root.clone(),
                    status: "completed".into(),
                    total_files: 1,
                    imported_files: 1,
                    skipped_files: 0,
                    failed_files: 0,
                    bytes_total: 10,
                    bytes_done: 10,
                    settings_json: "{}".into(),
                },
                &[HistoryFile {
                    source_path: imported_source.clone(),
                    destination_path: Some(imported_destination.clone()),
                    file_size: Some(10),
                    outcome: "imported".into(),
                    error_code: None,
                    detail: None,
                    detection_method: None,
                    hash_cache_used: false,
                    sha256: None,
                    hash_algorithm_version: None,
                    duplicate_status: None,
                }],
            )
            .unwrap();

        let failed_source = temp.path().join("source/failed.arw");
        history
            .record_session(
                &HistorySession {
                    session_id: "failed-copy".into(),
                    started_at: "2026-11-08T10:02:00Z".into(),
                    ended_at: Some("2026-11-08T10:03:00Z".into()),
                    source_path: temp.path().join("source"),
                    destination_path: root.clone(),
                    status: "completed_with_errors".into(),
                    total_files: 1,
                    imported_files: 0,
                    skipped_files: 0,
                    failed_files: 1,
                    bytes_total: 10,
                    bytes_done: 0,
                    settings_json: "{}".into(),
                },
                &[HistoryFile {
                    source_path: failed_source.clone(),
                    destination_path: None,
                    file_size: Some(10),
                    outcome: "failed".into(),
                    error_code: Some("io".into()),
                    detail: Some("injected failure".into()),
                    detection_method: None,
                    hash_cache_used: false,
                    sha256: None,
                    hash_algorithm_version: None,
                    duplicate_status: None,
                }],
            )
            .unwrap();
        drop(history);

        let journal = Journal::open(&paths.journal).unwrap();
        journal
            .append(&JournalEvent::SessionStarted {
                session_id: "history-before-journal-finish".into(),
                session_tag: "finished".into(),
                destination_root: root.clone(),
                started_at: "2026-11-08T10:00:00Z".into(),
            })
            .unwrap();
        journal
            .append(&JournalEvent::FileStarted {
                session_id: "history-before-journal-finish".into(),
                source_path: imported_source.clone(),
                destination_path: imported_destination,
            })
            .unwrap();
        journal
            .append(&JournalEvent::FileFinished {
                session_id: "history-before-journal-finish".into(),
                source_path: imported_source,
            })
            .unwrap();
        journal
            .append(&JournalEvent::SessionStarted {
                session_id: "failed-copy".into(),
                session_tag: "failed".into(),
                destination_root: root.clone(),
                started_at: "2026-11-08T10:02:00Z".into(),
            })
            .unwrap();
        journal
            .append(&JournalEvent::FileStarted {
                session_id: "failed-copy".into(),
                source_path: failed_source.clone(),
                destination_path: root.join("failed.arw"),
            })
            .unwrap();
        drop(journal);

        assert_eq!(ImportSession::reconcile_startup(&paths).unwrap(), 2);
        assert_eq!(ImportSession::reconcile_startup(&paths).unwrap(), 0);

        let journal = Journal::open(&paths.journal).unwrap();
        let recoverable = journal.recoverable_sessions().unwrap();
        assert_eq!(recoverable.len(), 1);
        assert_eq!(recoverable[0].session_id, "failed-copy");
        assert_eq!(recoverable[0].pending_files.len(), 1);
        assert_eq!(recoverable[0].pending_files[0].source_path, failed_source);
    }

    /// The core regression test for the "100 % but not done" bug: once every
    /// file has been transferred, the session must pass through an explicit
    /// `Finalizing` state - already carrying full progress - strictly before
    /// `Completed`, not sit in `Importing` until history/journal writes
    /// finish. Covers "viele kleine Dateien".
    #[test]
    fn many_small_files_pass_through_finalizing_with_full_progress_before_completed() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("source");
        let destination = temp.path().join("destination");
        write_files(&source, 30, 16);

        let session = new_test_session(temp.path());
        session
            .scan(&source, &destination, Settings::default())
            .unwrap();
        assert!(session.snapshot().session_id.is_none());

        let (tx, rx) = mpsc::channel::<SessionSnapshot>();
        let session_id = session
            .start_import(move |snap| {
                let _ = tx.send(snap);
            })
            .unwrap();
        let snapshots = collect_until_terminal(&rx);

        assert!(snapshots
            .iter()
            .all(|snapshot| { snapshot.session_id.as_deref() == Some(session_id.as_str()) }));
        assert_eq!(snapshots.last().unwrap().state, ImportState::Completed);
        let finalizing_index = snapshots
            .iter()
            .position(|s| s.state == ImportState::Finalizing)
            .expect("Finalizing must be observed before Completed");
        assert!(finalizing_index < snapshots.len() - 1);

        let progress = snapshots[finalizing_index].progress.as_ref().unwrap();
        assert_eq!(progress.files_done, 30);
        assert_eq!(progress.bytes_done, progress.bytes_total);

        let result = snapshots.last().unwrap().result.as_ref().unwrap();
        assert_eq!(result.progress.imported, 30);
        assert!(result.failures.is_empty());
        assert!(result.history_error.is_none());
    }

    /// Covers "große Dateien": byte progress must reach 100 % (in more than
    /// one step, since the file is bigger than the copy buffer) before
    /// `Finalizing`/`Completed`, proving the two are decoupled instead of
    /// the UI relying on history persistence to know transfer is done.
    #[test]
    fn large_file_reaches_full_byte_progress_before_finalizing_and_completed() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("source");
        let destination = temp.path().join("destination");
        write_files(&source, 1, 3 * crate::copier::DEFAULT_BUFFER);

        let session = new_test_session(temp.path());
        session
            .scan(&source, &destination, Settings::default())
            .unwrap();

        let (tx, rx) = mpsc::channel::<SessionSnapshot>();
        session
            .start_import(move |snap| {
                let _ = tx.send(snap);
            })
            .unwrap();
        let snapshots = collect_until_terminal(&rx);

        assert_eq!(snapshots.last().unwrap().state, ImportState::Completed);
        let full_progress_index = snapshots
            .iter()
            .position(|s| {
                s.progress
                    .as_ref()
                    .is_some_and(|p| p.bytes_total > 0 && p.bytes_done == p.bytes_total)
            })
            .expect("byte progress must reach 100% at some point");
        let completed_index = snapshots.len() - 1;
        assert!(
            full_progress_index < completed_index,
            "100% byte progress must be observed strictly before Completed"
        );
        // The snapshot that first reaches 100% bytes must not itself already
        // be Completed (there must be a finalizing step in between, not an
        // instant jump from full progress straight to done).
        assert_ne!(snapshots[full_progress_index].state, ImportState::Completed);
    }

    /// Covers "parallele Verarbeitung": every file must still be imported
    /// exactly once and the session must still reach `Completed` when
    /// multiple workers copy concurrently.
    #[test]
    fn parallel_import_completes_with_every_file_copied() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("source");
        let destination = temp.path().join("destination");
        write_files(&source, 24, 32);

        let session = new_test_session(temp.path());
        let settings = Settings {
            parallelism: Parallelism::Manual(4),
            ..Settings::default()
        };
        session.scan(&source, &destination, settings).unwrap();

        let (tx, rx) = mpsc::channel::<SessionSnapshot>();
        session
            .start_import(move |snap| {
                let _ = tx.send(snap);
            })
            .unwrap();
        let snapshots = collect_until_terminal(&rx);

        assert_eq!(snapshots.last().unwrap().state, ImportState::Completed);
        let result = snapshots.last().unwrap().result.as_ref().unwrap();
        assert_eq!(result.progress.imported, 24);
        assert_eq!(std::fs::read_dir(&destination).unwrap().count(), 1); // one dated subfolder
    }

    /// Covers "Abbruch": cancelling must still finalize (persist whatever
    /// was done) and end in `Cancelled`, never `Completed` and never stuck.
    #[test]
    fn cancelling_still_finalizes_and_ends_cancelled_not_completed() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("source");
        let destination = temp.path().join("destination");
        write_files(&source, 10, 4096);

        let session = new_test_session(temp.path());
        session
            .scan(&source, &destination, Settings::default())
            .unwrap();

        let cancel_session = session.clone();
        let cancelled_once = AtomicBool::new(false);
        let (tx, rx) = mpsc::channel::<SessionSnapshot>();
        session
            .start_import(move |snap| {
                if snap.state == ImportState::Importing
                    && !cancelled_once.swap(true, Ordering::SeqCst)
                {
                    // Deterministic, no sleeps: cancels as soon as the
                    // importing phase is observed, instead of racing a timer
                    // against the copy loop.
                    let _ = cancel_session.cancel();
                }
                let _ = tx.send(snap);
            })
            .unwrap();
        let snapshots = collect_until_terminal(&rx);

        assert_eq!(snapshots.last().unwrap().state, ImportState::Cancelled);
        assert!(
            snapshots.iter().any(|s| s.state == ImportState::Finalizing),
            "a cancelled run must still pass through Finalizing to persist partial results"
        );
    }

    #[test]
    fn cancel_accepted_after_last_copy_wins_over_engine_completed_summary() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("source");
        let destination = temp.path().join("destination");
        write_files(&source, 1, 128);

        let session = new_test_session(temp.path());
        session
            .scan(&source, &destination, Settings::default())
            .unwrap();

        let (last_file_finished_tx, last_file_finished_rx) = mpsc::channel();
        let (resume_tx, resume_rx) = mpsc::channel();
        let resume_rx = Arc::new(Mutex::new(resume_rx));
        let blocked = Arc::new(AtomicBool::new(false));
        let (snapshot_tx, snapshot_rx) = mpsc::channel::<SessionSnapshot>();
        let session_id = session
            .start_import({
                let resume_rx = Arc::clone(&resume_rx);
                let blocked = Arc::clone(&blocked);
                move |snapshot| {
                    let all_files_finished = snapshot.progress.as_ref().is_some_and(|progress| {
                        progress.files_total > 0 && progress.files_done == progress.files_total
                    });
                    if snapshot.state == ImportState::Importing
                        && all_files_finished
                        && !blocked.swap(true, Ordering::SeqCst)
                    {
                        last_file_finished_tx.send(()).unwrap();
                        resume_rx
                            .lock()
                            .unwrap()
                            .recv_timeout(Duration::from_secs(10))
                            .unwrap();
                    }
                    snapshot_tx.send(snapshot).unwrap();
                }
            })
            .unwrap();

        last_file_finished_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("worker should pause after reporting the final copied file");
        assert_eq!(session.cancel().unwrap().state, ImportState::Cancelling);
        resume_tx.send(()).unwrap();
        let snapshots = collect_until_terminal(&snapshot_rx);
        let result = snapshots.last().unwrap().result.as_ref().unwrap();
        assert_eq!(snapshots.last().unwrap().state, ImportState::Cancelled);
        assert_eq!(result.end, RunEnd::Cancelled);

        let history = HistoryStore::open(&temp.path().join("history.sqlite")).unwrap();
        assert_eq!(
            history.get_session(&session_id).unwrap().unwrap().status,
            "cancelled"
        );
        assert!(Journal::open(&temp.path().join("journal.jsonl"))
            .unwrap()
            .recoverable_sessions()
            .unwrap()
            .is_empty());
    }

    /// Covers "History-Fehler": a failed history write must never be
    /// reported as a plain `Completed`.
    #[test]
    fn persistence_failure_never_reports_plain_completed() {
        assert_eq!(
            finish_command(RunEnd::Completed, true),
            Command::Finish { with_errors: true }
        );
        assert_eq!(
            finish_command(RunEnd::Completed, false),
            Command::Finish { with_errors: false }
        );
        assert_eq!(
            finish_command(RunEnd::CompletedWithErrors, true),
            Command::Finish { with_errors: true }
        );
        // A history write failure must not retroactively turn a cancelled
        // run into anything other than `Cancelled`.
        assert_eq!(
            finish_command(RunEnd::Cancelled, true),
            Command::CancelReached
        );
    }

    #[test]
    fn file_start_journal_failure_cancels_the_copy_before_it_can_complete() {
        let journal = Journal::with_output(
            PathBuf::from("injected"),
            FailsOnSync {
                fail_at: 1,
                calls: AtomicUsize::new(0),
            },
        );
        let control = Control::default();
        let errors = Mutex::new(Vec::new());
        let start_failed = AtomicBool::new(false);
        let sink = JournalEventSink {
            journal: &journal,
            session_id: "session",
            control: &control,
            errors: &errors,
            start_failed: &start_failed,
        };

        sink.record(&EngineEvent::CopyStarted {
            index: 0,
            source: PathBuf::from("source.arw"),
            destination: PathBuf::from("destination.arw"),
        });

        assert!(control.is_cancelled());
        assert!(start_failed.load(Ordering::SeqCst));
        assert_eq!(errors.lock().unwrap().len(), 1);
    }

    #[test]
    fn file_finish_journal_failure_is_reported_as_a_session_error() {
        let journal = Journal::with_output(
            PathBuf::from("injected"),
            FailsOnSync {
                fail_at: 2,
                calls: AtomicUsize::new(0),
            },
        );
        let control = Control::default();
        let errors = Mutex::new(Vec::new());
        let start_failed = AtomicBool::new(false);
        let sink = JournalEventSink {
            journal: &journal,
            session_id: "session",
            control: &control,
            errors: &errors,
            start_failed: &start_failed,
        };
        let source = PathBuf::from("source.arw");
        sink.record(&EngineEvent::CopyStarted {
            index: 0,
            source: source.clone(),
            destination: PathBuf::from("destination.arw"),
        });
        sink.record(&EngineEvent::FileFinished {
            index: 0,
            result: crate::engine::FileResult {
                source,
                file_size: 10,
                outcome: Outcome::Imported {
                    destination: PathBuf::from("destination.arw"),
                    bytes: 10,
                },
                duplicate_check: None,
            },
        });

        assert!(!control.is_cancelled());
        assert!(!start_failed.load(Ordering::SeqCst));
        assert_eq!(errors.lock().unwrap().len(), 1);
        assert_eq!(
            finish_command(RunEnd::Completed, true),
            Command::Finish { with_errors: true }
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn final_journal_write_failure_prevents_clean_completion() {
        // /dev/full rejects every append, including SessionStarted, so
        // exercise the terminal append directly rather than pretending this
        // is an end-to-end session failure injection.
        let journal = Journal::open(Path::new("/dev/full")).unwrap();
        let error = ImportSession::finish_journal(&journal, "test-session", "completed")
            .expect_err("writes to /dev/full must fail rather than report success");
        assert!(error.to_string().contains("journal I/O error"));
        assert_eq!(
            finish_command(RunEnd::Completed, true),
            Command::Finish { with_errors: true }
        );
    }

    /// Covers "Journal-Fehler": if the recovery journal cannot even be
    /// opened, the session must fail cleanly before touching any file,
    /// instead of panicking or silently importing without a recovery trail.
    /// A write failure after the journal is open is reported in the session
    /// result and prevents a clean Completed state. The Linux terminal-write
    /// test exercises the append itself because /dev/full also fails startup.
    #[cfg(unix)]
    #[test]
    fn unusable_journal_path_fails_the_session_before_touching_files() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("source");
        let destination = temp.path().join("destination");
        write_files(&source, 3, 16);
        // A directory in place of the journal file: `Journal::open`'s
        // `OpenOptions::open` call fails on every platform.
        let journal_dir = temp.path().join("journal.jsonl");
        std::fs::create_dir_all(&journal_dir).unwrap();

        let session = ImportSession::new(SessionPaths {
            history_db: temp.path().join("history.sqlite"),
            journal: journal_dir,
        });
        session
            .scan(&source, &destination, Settings::default())
            .unwrap();

        let (tx, rx) = mpsc::channel::<SessionSnapshot>();
        session
            .start_import(move |snap| {
                let _ = tx.send(snap);
            })
            .unwrap();
        let snapshots = collect_until_terminal(&rx);

        assert_eq!(snapshots.last().unwrap().state, ImportState::Failed);
        assert!(snapshots.last().unwrap().error.is_some());
        let copied = std::fs::read_dir(&destination)
            .map(|rd| rd.count())
            .unwrap_or(0);
        assert_eq!(copied, 0);
    }
}
