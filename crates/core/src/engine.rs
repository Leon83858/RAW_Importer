//! Import execution: plans each file, resolves conflicts, copies safely and
//! reports per-file results. Runs with bounded parallelism (master prompt §13).
//!
//! The engine does not decide *whether* an import may start; the caller drives
//! the [`crate::state`] machine and calls [`run_import`] in state `Importing`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use serde::Serialize;

use crate::copier::{copy_file, CopyOptions};
use crate::destination::{plan_relative_dir, StructureOptions};
use crate::duplicates::{
    decide, detect_content_duplicates, ConflictPolicy, ContentDuplicateError,
    ContentDuplicateReport, Decision, DuplicateScope, DuplicateSearchContext, Incoming,
    Reservations, SkipReason,
};
use crate::error::{CoreError, ErrorCode};
use crate::history::{HistoryError, HistoryStore};
use crate::metadata::{resolve_date, DatePolicy, FileTimes, ResolvedDate};
use crate::scanner::ScannedFile;
use crate::settings::DuplicateSettings;
use crate::state::Control;

/// Worker count. `Auto` is deliberately small: imports are I/O-bound and a
/// single card reader or HDD gets slower with many parallel streams (2.x used
/// the CPU core count, B12). Tuned by measurements in phase 8.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case", tag = "mode", content = "workers")]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[cfg_attr(feature = "typescript", ts(export))]
pub enum Parallelism {
    Sequential,
    #[default]
    Auto,
    Manual(u8),
}

pub const MAX_WORKERS: usize = 8;

type WorkerSlot = Mutex<Option<(Outcome, Option<ContentDuplicateReport>)>>;

impl Parallelism {
    pub fn workers(self) -> usize {
        match self {
            Parallelism::Sequential => 1,
            Parallelism::Auto => 2,
            Parallelism::Manual(n) => (n as usize).clamp(1, MAX_WORKERS),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ImportJob {
    pub destination_root: PathBuf,
    pub files: Vec<ScannedFile>,
    pub structure: StructureOptions,
    pub date_policy: DatePolicy,
    pub duplicate_settings: DuplicateSettings,
    pub conflict: ConflictPolicy,
    pub copy: CopyOptions,
    pub parallelism: Parallelism,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Outcome {
    Imported {
        destination: PathBuf,
        bytes: u64,
    },
    Skipped {
        reason: SkipReason,
        existing: PathBuf,
    },
    Failed {
        code: ErrorCode,
        detail: String,
    },
    /// Not processed because the run was cancelled first.
    NotProcessed,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileResult {
    pub source: PathBuf,
    pub file_size: u64,
    pub outcome: Outcome,
    pub duplicate_check: Option<ContentDuplicateReport>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[cfg_attr(feature = "typescript", ts(export))]
pub enum RunEnd {
    Completed,
    CompletedWithErrors,
    Cancelled,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Counters {
    pub total: usize,
    pub imported: usize,
    pub skipped: usize,
    pub failed: usize,
    pub bytes_total: u64,
    pub bytes_done: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct RunSummary {
    pub end: RunEnd,
    pub counters: Counters,
    pub results: Vec<FileResult>,
}

#[derive(Debug, Clone)]
pub struct ImportSessionContext {
    pub session_id: String,
    pub source_root: PathBuf,
    pub started_at: String,
}

/// Error from the file-transfer phase (preflight content-duplicate lookups
/// and the copy loop itself). History *write* failures are reported
/// separately by [`record_import_history`], since persisting results is a
/// distinct phase from transferring files (see `ImportSession::run`).
#[derive(Debug, thiserror::Error)]
pub enum ImportRunError {
    #[error(transparent)]
    History(#[from] HistoryError),
    #[error(transparent)]
    Duplicate(#[from] ContentDuplicateError),
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum EngineEvent {
    FileStarted {
        index: usize,
        source: PathBuf,
    },
    /// The destination name is reserved and the copy is about to begin.
    /// Emitted before any byte is written; used by the recovery journal.
    CopyStarted {
        index: usize,
        source: PathBuf,
        destination: PathBuf,
    },
    Bytes {
        delta: u64,
    },
    FileFinished {
        index: usize,
        result: FileResult,
    },
}

/// Resolves the folder date using the job policy and the scanner's file times.
pub fn file_date(file: &ScannedFile, policy: &DatePolicy) -> Option<ResolvedDate> {
    resolve_date(
        &file.path,
        FileTimes {
            modified: file.modified,
            created: file.created,
        },
        policy,
    )
}

struct Worker<'a> {
    job: &'a ImportJob,
    reservations: &'a Reservations,
    control: &'a Control,
    observer: &'a (dyn Fn(EngineEvent) + Sync),
}

fn process_one(index: usize, file: &ScannedFile, w: &Worker<'_>) -> Outcome {
    let Worker {
        job,
        reservations,
        control,
        observer,
    } = *w;
    let on_bytes = |delta: u64| observer(EngineEvent::Bytes { delta });
    let Some(date) = file_date(file, &job.date_policy) else {
        return failed(&CoreError::DateUnavailable(file.path.clone()));
    };
    let rel = match plan_relative_dir(date.date, &file.rel_dir, file.file_name(), &job.structure) {
        Ok(r) => r,
        Err(e) => return failed(&e),
    };
    let dir = job.destination_root.join(rel);
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return failed(&CoreError::io(&dir, e));
    }

    // A name can be taken by another process between decision and finalise;
    // then we decide again (bounded).
    for _ in 0..3 {
        let decision = match decide(
            Incoming {
                path: &file.path,
                size: file.size,
                file_name: file.file_name(),
            },
            &dir,
            job.conflict,
            reservations,
            &job.copy.session_tag,
            control,
        ) {
            Ok(d) => d,
            Err(e) => return failed(&e),
        };
        let target = match decision {
            Decision::Skip { reason, existing } => return Outcome::Skipped { reason, existing },
            Decision::Copy(p) => p,
        };
        observer(EngineEvent::CopyStarted {
            index,
            source: file.path.clone(),
            destination: target.clone(),
        });
        let result = copy_file(&file.path, &target, &job.copy, control, on_bytes);
        reservations.release(&target);
        match result {
            Ok(report) => {
                return Outcome::Imported {
                    destination: target,
                    bytes: report.bytes,
                }
            }
            Err(CoreError::DestinationExists(_)) => continue,
            Err(e) => return failed(&e),
        }
    }
    failed(&CoreError::DestinationExists(dir.join(file.file_name())))
}

fn failed(e: &CoreError) -> Outcome {
    Outcome::Failed {
        code: e.code(),
        detail: e.to_string(),
    }
}

/// Runs the import. Blocks until all workers finished; call it from a
/// background thread. `observer` must be cheap (throttle in the caller).
pub fn run_import(
    job: &ImportJob,
    control: &Control,
    observer: &(dyn Fn(EngineEvent) + Sync),
) -> RunSummary {
    if job.duplicate_settings.content_detection_enabled {
        return history_required_summary(job);
    }
    run_import_inner(
        job,
        control,
        observer,
        vec![None; job.files.len()],
        vec![None; job.files.len()],
    )
}

/// Runs a job after hash-based duplicate preflight using the supplied SQLite store.
/// Preflight is deterministic and completes before copy workers start.
///
/// This only transfers files; it does not persist the session to history.
/// Once every file has been transferred (imported, skipped, failed, or left
/// `NotProcessed` by a cancellation), call [`record_import_history`]
/// separately to persist the result. Splitting the two keeps "file transfer
/// progress" (tracked per-file via `observer`) and "session finalization"
/// (a single bulk write with no per-file progress) distinct, so a caller can
/// report an explicit finalizing phase in between instead of appearing
/// stuck once the last byte has been copied.
pub fn run_import_with_history(
    job: &ImportJob,
    history: &mut HistoryStore,
    control: &Control,
    observer: &(dyn Fn(EngineEvent) + Sync),
) -> Result<RunSummary, ImportRunError> {
    let mut preflight_outcomes = vec![None; job.files.len()];
    let mut duplicate_checks = vec![None; job.files.len()];
    if job.duplicate_settings.content_detection_enabled {
        let previous_imports = if job
            .duplicate_settings
            .scopes
            .contains(&DuplicateScope::PreviousImports)
        {
            history.previous_import_paths()?
        } else {
            Vec::new()
        };

        for (index, file) in job.files.iter().enumerate() {
            if file_date(file, &job.date_policy).is_none() {
                continue;
            }
            let planned = match planned_dir(
                file,
                &job.destination_root,
                &job.structure,
                &job.date_policy,
            ) {
                Ok(path) => path,
                Err(_) => continue,
            };
            let current_session_files: Vec<_> = job.files[..index]
                .iter()
                .map(|scanned| scanned.path.clone())
                .collect();
            let report = detect_content_duplicates(
                history,
                &job.duplicate_settings,
                &file.path,
                &DuplicateSearchContext {
                    planned_destination_dir: &planned,
                    destination_root: &job.destination_root,
                    current_session_files: &current_session_files,
                    previous_imports: &previous_imports,
                },
                control,
            )?;
            if let Some(report) = report {
                if job.conflict == ConflictPolicy::SkipIdentical {
                    if let Some(existing) = report.matches.first() {
                        preflight_outcomes[index] = Some(Outcome::Skipped {
                            reason: SkipReason::IdenticalContent,
                            existing: existing.path.clone(),
                        });
                    }
                }
                duplicate_checks[index] = Some(report);
            }
        }
    }
    let summary = run_import_inner(job, control, observer, preflight_outcomes, duplicate_checks);
    Ok(summary)
}

/// Persists an already-finished [`RunSummary`] (from
/// [`run_import_with_history`]) to the history database: one session row and
/// one row per file, written in a single transaction. Kept separate from the
/// copy loop so callers can report a distinct "finalizing" phase for this
/// bulk, no-per-file-progress write (see [`run_import_with_history`]).
pub fn record_import_history(
    history: &mut HistoryStore,
    job: &ImportJob,
    session: &ImportSessionContext,
    summary: &RunSummary,
) -> Result<(), HistoryError> {
    let history_session = history_session(job, session, summary)?;
    let files = history_files(job, summary);
    history.record_session(&history_session, &files)
}

fn history_session(
    job: &ImportJob,
    context: &ImportSessionContext,
    summary: &RunSummary,
) -> Result<crate::history::HistorySession, HistoryError> {
    let settings_json = serde_json::to_string(&serde_json::json!({
        "structure": job.structure,
        "date_policy": job.date_policy,
        "duplicate_settings": job.duplicate_settings,
        "conflict": job.conflict,
        "parallelism": job.parallelism,
        "verify_hash": job.copy.verify_hash,
        "preserve_mtime": job.copy.preserve_mtime,
    }))?;
    let status = match summary.end {
        RunEnd::Completed => "completed",
        RunEnd::CompletedWithErrors => "completed_with_errors",
        RunEnd::Cancelled => "cancelled",
    };
    Ok(crate::history::HistorySession {
        session_id: context.session_id.clone(),
        started_at: context.started_at.clone(),
        ended_at: Some(chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Nanos, true)),
        source_path: context.source_root.clone(),
        destination_path: job.destination_root.clone(),
        status: status.into(),
        total_files: summary.counters.total as u64,
        imported_files: summary.counters.imported as u64,
        skipped_files: summary.counters.skipped as u64,
        failed_files: summary.counters.failed as u64,
        bytes_total: summary.counters.bytes_total,
        bytes_done: summary.counters.bytes_done,
        settings_json,
    })
}

fn history_files(job: &ImportJob, summary: &RunSummary) -> Vec<crate::history::HistoryFile> {
    let scanned_by_path: HashMap<_, _> = job
        .files
        .iter()
        .map(|file| (file.path.as_path(), file))
        .collect();
    summary
        .results
        .iter()
        .map(|result| {
            let planned = scanned_by_path
                .get(result.source.as_path())
                .and_then(|file| {
                    planned_dir(
                        file,
                        &job.destination_root,
                        &job.structure,
                        &job.date_policy,
                    )
                    .ok()
                    .map(|dir| dir.join(file.file_name()))
                });
            let (outcome, destination_path, error_code, detail) = match &result.outcome {
                Outcome::Imported {
                    destination,
                    bytes: _,
                } => ("imported", Some(destination.clone()), None, None),
                Outcome::Skipped { reason, .. } => {
                    let name = match reason {
                        SkipReason::DestinationExists => "skipped_destination_exists",
                        SkipReason::IdenticalContent => "skipped_identical_content",
                    };
                    (name, planned, None, None)
                }
                Outcome::Failed { code, detail } => {
                    let error_code = serde_json::to_value(code)
                        .ok()
                        .and_then(|value| value.as_str().map(str::to_owned));
                    ("failed", planned, error_code, Some(detail.clone()))
                }
                Outcome::NotProcessed => ("not_processed", planned, None, None),
            };
            let duplicate_status = result.duplicate_check.as_ref().map(|report| {
                if report.matches.is_empty() {
                    if report.candidate_paths_checked == 0 {
                        "no_candidates".to_string()
                    } else {
                        "verified_unique".to_string()
                    }
                } else {
                    "verified_duplicate".to_string()
                }
            });
            crate::history::HistoryFile {
                source_path: result.source.clone(),
                destination_path,
                file_size: Some(result.file_size),
                outcome: outcome.into(),
                error_code,
                detail,
                detection_method: result
                    .duplicate_check
                    .as_ref()
                    .map(|_| "sha256".to_string()),
                hash_cache_used: result
                    .duplicate_check
                    .as_ref()
                    .is_some_and(|report| report.cached_hashes_used > 0),
                sha256: result
                    .duplicate_check
                    .as_ref()
                    .map(|report| report.source_hash.sha256),
                hash_algorithm_version: result.duplicate_check.as_ref().map(|_| 1),
                duplicate_status,
            }
        })
        .collect()
}

fn history_required_summary(job: &ImportJob) -> RunSummary {
    let detail = "content duplicate detection requires run_import_with_history".to_string();
    let results: Vec<_> = job
        .files
        .iter()
        .map(|file| FileResult {
            source: file.path.clone(),
            file_size: file.size,
            outcome: Outcome::Failed {
                code: ErrorCode::Database,
                detail: detail.clone(),
            },
            duplicate_check: None,
        })
        .collect();
    let failed = results.len();
    RunSummary {
        end: if failed == 0 {
            RunEnd::Completed
        } else {
            RunEnd::CompletedWithErrors
        },
        counters: Counters {
            total: failed,
            failed,
            bytes_total: job.files.iter().map(|file| file.size).sum(),
            ..Default::default()
        },
        results,
    }
}

fn run_import_inner(
    job: &ImportJob,
    control: &Control,
    observer: &(dyn Fn(EngineEvent) + Sync),
    preflight_outcomes: Vec<Option<Outcome>>,
    duplicate_checks: Vec<Option<ContentDuplicateReport>>,
) -> RunSummary {
    let n = job.files.len();
    let next = AtomicUsize::new(0);
    let reservations = Reservations::default();
    let slots: Vec<WorkerSlot> = (0..n).map(|_| Mutex::new(None)).collect();
    let worker = Worker {
        job,
        reservations: &reservations,
        control,
        observer,
    };

    let workers = job.parallelism.workers().min(n.max(1));
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| loop {
                // Safe boundary: pause/cancel take effect between files.
                if !control.wait_if_paused() {
                    break;
                }
                let i = next.fetch_add(1, Ordering::SeqCst);
                if i >= n {
                    break;
                }
                let file = &job.files[i];
                observer(EngineEvent::FileStarted {
                    index: i,
                    source: file.path.clone(),
                });
                let duplicate_check = duplicate_checks[i].clone();
                let mut outcome = preflight_outcomes[i]
                    .clone()
                    .unwrap_or_else(|| process_one(i, file, &worker));
                if matches!(
                    &outcome,
                    Outcome::Failed {
                        code: ErrorCode::Cancelled,
                        ..
                    }
                ) {
                    outcome = Outcome::NotProcessed;
                }
                observer(EngineEvent::FileFinished {
                    index: i,
                    result: FileResult {
                        source: file.path.clone(),
                        file_size: file.size,
                        outcome: outcome.clone(),
                        duplicate_check: duplicate_check.clone(),
                    },
                });
                *slots[i].lock().unwrap_or_else(|e| e.into_inner()) =
                    Some((outcome, duplicate_check));
            });
        }
    });

    let mut counters = Counters {
        total: n,
        bytes_total: job.files.iter().map(|f| f.size).sum(),
        ..Default::default()
    };
    let results: Vec<FileResult> = job
        .files
        .iter()
        .zip(slots)
        .map(|(f, slot)| {
            let (outcome, duplicate_check) = slot
                .into_inner()
                .unwrap_or_else(|e| e.into_inner())
                .unwrap_or((Outcome::NotProcessed, None));
            match &outcome {
                Outcome::Imported { bytes, .. } => {
                    counters.imported += 1;
                    counters.bytes_done += bytes;
                }
                Outcome::Skipped { .. } => counters.skipped += 1,
                Outcome::Failed { .. } => counters.failed += 1,
                Outcome::NotProcessed => {}
            }
            FileResult {
                source: f.path.clone(),
                file_size: f.size,
                outcome,
                duplicate_check,
            }
        })
        .collect();

    let end = if control.is_cancelled() {
        RunEnd::Cancelled
    } else if counters.failed > 0 {
        RunEnd::CompletedWithErrors
    } else {
        RunEnd::Completed
    };
    RunSummary {
        end,
        counters,
        results,
    }
}

/// Convenience for previews: the planned destination directory of a file.
pub fn planned_dir(
    file: &ScannedFile,
    job_root: &Path,
    structure: &StructureOptions,
    date_policy: &DatePolicy,
) -> Result<PathBuf, CoreError> {
    let date = file_date(file, date_policy)
        .ok_or_else(|| CoreError::DateUnavailable(file.path.clone()))?;
    Ok(job_root.join(plan_relative_dir(
        date.date,
        &file.rel_dir,
        file.file_name(),
        structure,
    )?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::destination::Layout;
    use std::time::SystemTime;
    use tempfile::tempdir;

    /// `Flat` layout and a shared `modified` time keep destination
    /// assertions a plain, non-recursive directory listing.
    fn scanned(path: PathBuf) -> ScannedFile {
        let size = std::fs::metadata(&path).unwrap().len();
        ScannedFile {
            path,
            rel_dir: PathBuf::new(),
            size,
            modified: Some(SystemTime::now()),
            created: None,
        }
    }

    fn job(destination_root: PathBuf, files: Vec<ScannedFile>) -> ImportJob {
        ImportJob {
            destination_root,
            files,
            structure: StructureOptions {
                layout: Layout::Flat,
                ..StructureOptions::default()
            },
            date_policy: DatePolicy::default(),
            duplicate_settings: DuplicateSettings::default(),
            conflict: ConflictPolicy::Rename,
            copy: CopyOptions {
                session_tag: "test".into(),
                ..CopyOptions::default()
            },
            parallelism: Parallelism::Sequential,
        }
    }

    fn context(session_id: &str, source_root: PathBuf) -> ImportSessionContext {
        ImportSessionContext {
            session_id: session_id.into(),
            source_root,
            started_at: "2026-01-01T00:00:00Z".into(),
        }
    }

    /// Many small files (requirement: regression coverage for "viele kleine
    /// Dateien"). All must be imported and counted; `record_import_history`
    /// persists them in the one bulk write that happens after the copy loop.
    #[test]
    fn copies_many_small_files_and_counts_them_all() {
        let temp = tempdir().unwrap();
        let source_dir = temp.path().join("source");
        let dest_dir = temp.path().join("dest");
        std::fs::create_dir_all(&source_dir).unwrap();
        let files: Vec<_> = (0..50)
            .map(|i| {
                let path = source_dir.join(format!("f{i:03}.arw"));
                std::fs::write(&path, format!("payload-{i}")).unwrap();
                scanned(path)
            })
            .collect();

        let mut history = HistoryStore::open(&temp.path().join("history.sqlite")).unwrap();
        let j = job(dest_dir.clone(), files);
        let control = Control::new();
        let summary = run_import_with_history(&j, &mut history, &control, &|_event| {}).unwrap();

        assert_eq!(summary.counters.total, 50);
        assert_eq!(summary.counters.imported, 50);
        assert_eq!(summary.counters.failed, 0);
        assert_eq!(summary.end, RunEnd::Completed);
        assert_eq!(std::fs::read_dir(&dest_dir).unwrap().count(), 50);

        let context = context("many-small-files", source_dir);
        record_import_history(&mut history, &j, &context, &summary).unwrap();
        let session = history.get_session("many-small-files").unwrap().unwrap();
        assert_eq!(session.imported_files, 50);
        assert_eq!(history.list_files("many-small-files").unwrap().len(), 50);
    }

    /// Large file (requirement: regression coverage for "große Dateien"). A
    /// 3 MiB file at the default 1 MiB buffer must report progress in more
    /// than one `Bytes` step, proving byte progress is independent of (and
    /// precedes) the single `FileFinished`/finalization step.
    #[test]
    fn large_file_reports_incremental_byte_progress_before_finishing() {
        let temp = tempdir().unwrap();
        let source_dir = temp.path().join("source");
        let dest_dir = temp.path().join("dest");
        std::fs::create_dir_all(&source_dir).unwrap();
        let path = source_dir.join("big.arw");
        let payload = vec![0xABu8; 3 * crate::copier::DEFAULT_BUFFER];
        std::fs::write(&path, &payload).unwrap();
        let file = scanned(path);
        let file_size = file.size;

        let mut history = HistoryStore::open(&temp.path().join("history.sqlite")).unwrap();
        let j = job(dest_dir.clone(), vec![file]);
        let control = Control::new();

        let chunk_count = Mutex::new(0u64);
        let bytes_seen = Mutex::new(0u64);
        let bytes_at_finish = Mutex::new(None::<u64>);
        let summary = run_import_with_history(&j, &mut history, &control, &|event| match event {
            EngineEvent::Bytes { delta } => {
                *chunk_count.lock().unwrap() += 1;
                *bytes_seen.lock().unwrap() += delta;
            }
            EngineEvent::FileFinished { .. } => {
                // Captures the running total at the moment the file is
                // reported done: it must already equal the full file size,
                // proving byte progress never lags behind completion.
                *bytes_at_finish.lock().unwrap() = Some(*bytes_seen.lock().unwrap());
            }
            _ => {}
        })
        .unwrap();

        assert!(
            *chunk_count.lock().unwrap() > 1,
            "a 3 MiB file at a 1 MiB buffer must stream in multiple chunks"
        );
        assert_eq!(*bytes_seen.lock().unwrap(), file_size);
        assert_eq!(*bytes_at_finish.lock().unwrap(), Some(file_size));
        assert_eq!(summary.counters.imported, 1);
        assert_eq!(summary.counters.bytes_done, file_size);
    }

    /// Parallel processing (requirement: regression coverage for "parallele
    /// Verarbeitung"). Every file must be processed exactly once, regardless
    /// of worker count.
    #[test]
    fn parallel_workers_process_every_file_exactly_once() {
        let temp = tempdir().unwrap();
        let source_dir = temp.path().join("source");
        let dest_dir = temp.path().join("dest");
        std::fs::create_dir_all(&source_dir).unwrap();
        let files: Vec<_> = (0..40)
            .map(|i| {
                let path = source_dir.join(format!("f{i:03}.arw"));
                std::fs::write(&path, format!("payload-{i}")).unwrap();
                scanned(path)
            })
            .collect();

        let mut history = HistoryStore::open(&temp.path().join("history.sqlite")).unwrap();
        let mut j = job(dest_dir.clone(), files);
        j.parallelism = Parallelism::Manual(4);
        let control = Control::new();
        let summary = run_import_with_history(&j, &mut history, &control, &|_event| {}).unwrap();

        assert_eq!(summary.counters.total, 40);
        assert_eq!(summary.counters.imported, 40);
        let mut sources: Vec<_> = summary.results.iter().map(|r| r.source.clone()).collect();
        sources.sort();
        sources.dedup();
        assert_eq!(
            sources.len(),
            40,
            "every source file must appear exactly once"
        );
        assert_eq!(std::fs::read_dir(&dest_dir).unwrap().count(), 40);
    }

    /// Content-duplicate detection (requirement: regression coverage for
    /// "Hashing"). A byte-identical file already present at the planned
    /// destination must be skipped, proving the preflight hashing step still
    /// works after the copy/finalization split.
    #[test]
    fn content_duplicate_detection_skips_identical_file_before_copy() {
        let temp = tempdir().unwrap();
        let source_dir = temp.path().join("source");
        let dest_dir = temp.path().join("dest");
        std::fs::create_dir_all(&source_dir).unwrap();
        std::fs::create_dir_all(&dest_dir).unwrap();
        let source_path = source_dir.join("dup.arw");
        std::fs::write(&source_path, b"identical-bytes").unwrap();
        let file = scanned(source_path);
        // Pre-existing file with the same bytes under a different name, at
        // the (flat) planned destination.
        std::fs::write(dest_dir.join("already-there.arw"), b"identical-bytes").unwrap();

        let mut history = HistoryStore::open(&temp.path().join("history.sqlite")).unwrap();
        let mut j = job(dest_dir.clone(), vec![file]);
        j.conflict = ConflictPolicy::SkipIdentical;
        j.duplicate_settings = DuplicateSettings {
            content_detection_enabled: true,
            scopes: [DuplicateScope::DestinationDirectory].into_iter().collect(),
            use_hash_cache: true,
            force_rehash: false,
        };
        let control = Control::new();
        let summary = run_import_with_history(&j, &mut history, &control, &|_event| {}).unwrap();

        assert_eq!(summary.counters.skipped, 1);
        assert_eq!(summary.counters.imported, 0);
        assert!(matches!(
            summary.results[0].outcome,
            Outcome::Skipped {
                reason: SkipReason::IdenticalContent,
                ..
            }
        ));
        // Only the pre-existing file is on disk; nothing new was copied.
        assert_eq!(std::fs::read_dir(&dest_dir).unwrap().count(), 1);
    }

    /// Cancellation (requirement: regression coverage for "Abbruch").
    /// Cancelling from inside the observer (deterministic, no sleeps) as
    /// soon as the first file starts must stop further files from starting
    /// and end the run as `Cancelled`, with the in-flight file reported as
    /// `NotProcessed` rather than silently dropped.
    #[test]
    fn cancellation_stops_further_files_and_ends_the_run_as_cancelled() {
        let temp = tempdir().unwrap();
        let source_dir = temp.path().join("source");
        let dest_dir = temp.path().join("dest");
        std::fs::create_dir_all(&source_dir).unwrap();
        let files: Vec<_> = (0..10)
            .map(|i| {
                let path = source_dir.join(format!("f{i:03}.arw"));
                std::fs::write(&path, format!("payload-{i}")).unwrap();
                scanned(path)
            })
            .collect();

        let mut history = HistoryStore::open(&temp.path().join("history.sqlite")).unwrap();
        let mut j = job(dest_dir.clone(), files);
        j.parallelism = Parallelism::Sequential;
        let control = Control::new();
        let summary = run_import_with_history(&j, &mut history, &control, &|event| {
            if matches!(event, EngineEvent::FileStarted { index: 0, .. }) {
                control.cancel();
            }
        })
        .unwrap();

        assert_eq!(summary.end, RunEnd::Cancelled);
        assert_eq!(summary.counters.imported, 0);
        assert!(
            summary
                .results
                .iter()
                .any(|r| matches!(r.outcome, Outcome::NotProcessed)),
            "at least the in-flight and all un-started files must be NotProcessed, got {:?}",
            summary.results
        );
    }

    /// History persistence errors (requirement: regression coverage for
    /// "History-Fehler"). `record_import_history` must surface a write
    /// failure instead of silently succeeding, so the caller (see
    /// `ImportSession::run`) can report `CompletedWithErrors` instead of
    /// `Completed`.
    #[test]
    fn record_import_history_rejects_a_duplicate_session_id() {
        let temp = tempdir().unwrap();
        let mut history = HistoryStore::open(&temp.path().join("history.sqlite")).unwrap();
        let j = job(temp.path().join("dest"), Vec::new());
        let context = context("fixed-session-id", temp.path().join("source"));
        let summary = RunSummary {
            end: RunEnd::Completed,
            counters: Counters::default(),
            results: Vec::new(),
        };

        record_import_history(&mut history, &j, &context, &summary).unwrap();
        let repeat = record_import_history(&mut history, &j, &context, &summary);
        assert!(
            repeat.is_err(),
            "writing the same session_id twice must fail, not overwrite silently"
        );
    }
}
