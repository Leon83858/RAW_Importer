//! Append-only import journal and non-destructive recovery discovery.
//!
//! Recovery only reports unfinished operations and attributable temp files;
//! it never removes or replaces user data.

use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::copier::TEMP_MARKER;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum JournalEvent {
    SessionStarted {
        session_id: String,
        session_tag: String,
        destination_root: PathBuf,
        started_at: String,
    },
    FileStarted {
        session_id: String,
        source_path: PathBuf,
        destination_path: PathBuf,
    },
    FileFinished {
        session_id: String,
        source_path: PathBuf,
    },
    SessionFinished {
        session_id: String,
        status: String,
        ended_at: String,
    },
    SessionStatusReconciled {
        session_id: String,
        status: String,
        ended_at: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingFile {
    pub source_path: PathBuf,
    pub destination_path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoverableSession {
    pub session_id: String,
    pub session_tag: String,
    pub destination_root: PathBuf,
    pub pending_files: Vec<PendingFile>,
    pub temp_files: Vec<PathBuf>,
}

#[derive(Debug, thiserror::Error)]
pub enum JournalError {
    #[error("journal I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("journal line {line} is invalid JSON: {source}")]
    Json {
        line: usize,
        #[source]
        source: serde_json::Error,
    },
    #[error("journal line {line} has inconsistent event order: {detail}")]
    Inconsistent { line: usize, detail: String },
    #[error("history contains unsupported terminal status {status:?}")]
    InvalidTerminalStatus { status: String },
    #[error("journal at {path} is unavailable after a previous write failure")]
    Poisoned { path: PathBuf },
}

pub(crate) trait JournalOutput: Write + Send {
    fn sync_data(&self) -> io::Result<()>;
}

impl JournalOutput for File {
    fn sync_data(&self) -> io::Result<()> {
        File::sync_data(self)
    }
}

pub struct Journal {
    path: PathBuf,
    writer: Mutex<Box<dyn JournalOutput>>,
    poisoned: AtomicBool,
}

impl Journal {
    pub fn open(path: &Path) -> Result<Self, JournalError> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent).map_err(|source| JournalError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        let repair_file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path)
            .map_err(|source| JournalError::Io {
                path: path.to_path_buf(),
                source,
            })?;
        truncate_unterminated_tail(&repair_file, path)?;
        drop(repair_file);
        let writer = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .map_err(|source| JournalError::Io {
                path: path.to_path_buf(),
                source,
            })?;
        Ok(Self {
            path: path.to_path_buf(),
            writer: Mutex::new(Box::new(writer)),
            poisoned: AtomicBool::new(false),
        })
    }

    pub fn append(&self, event: &JournalEvent) -> Result<(), JournalError> {
        let bytes = serde_json::to_vec(event).expect("journal events are serializable");
        let mut writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        if self.poisoned.load(Ordering::Acquire) {
            return Err(JournalError::Poisoned {
                path: self.path.clone(),
            });
        }
        let result = writer
            .write_all(&bytes)
            .and_then(|_| writer.write_all(b"\n"))
            .and_then(|_| writer.sync_data());
        if let Err(source) = result {
            self.poisoned.store(true, Ordering::Release);
            return Err(JournalError::Io {
                path: self.path.clone(),
                source,
            });
        }
        Ok(())
    }

    /// Brings terminal journal status in line with SQLite after a crash between
    /// the history transaction and its journal close record.
    pub fn reconcile_terminal_sessions(
        &self,
        history_sessions: &[(String, String, String)],
    ) -> Result<usize, JournalError> {
        let mut states = self.read_session_states()?;
        let mut reconciled = 0;
        for (session_id, status, ended_at) in history_sessions {
            let Some(state) = states.get_mut(session_id) else {
                continue;
            };
            if !is_terminal_status(status) {
                return Err(JournalError::InvalidTerminalStatus {
                    status: status.clone(),
                });
            }
            if state.terminal_status.as_deref() == Some(status) {
                continue;
            }

            let event = if state.terminal_status.is_some() {
                JournalEvent::SessionStatusReconciled {
                    session_id: session_id.clone(),
                    status: status.clone(),
                    ended_at: ended_at.clone(),
                }
            } else {
                JournalEvent::SessionFinished {
                    session_id: session_id.clone(),
                    status: status.clone(),
                    ended_at: ended_at.clone(),
                }
            };
            self.append(&event)?;
            state.terminal_status = Some(status.clone());
            reconciled += 1;
        }
        Ok(reconciled)
    }

    /// Returns unfinished sessions and only temp files attributable by name.
    pub fn recoverable_sessions(&self) -> Result<Vec<RecoverableSession>, JournalError> {
        let states = self.read_session_states()?;

        let mut recoverable = Vec::new();
        for (session_id, state) in states {
            let terminal = state.terminal_status.is_some();
            let pending_files: Vec<_> = state
                .pending
                .into_iter()
                .map(|(source_path, destination_path)| PendingFile {
                    source_path,
                    destination_path,
                })
                .collect();
            if terminal && pending_files.is_empty() {
                continue;
            }
            let mut temp_files = Vec::new();
            for pending in &pending_files {
                temp_files.extend(find_temp_files(
                    &pending.destination_path,
                    &state.session_tag,
                )?);
            }
            temp_files.sort();
            temp_files.dedup();
            recoverable.push(RecoverableSession {
                session_id,
                session_tag: state.session_tag,
                destination_root: state.destination_root,
                pending_files,
                temp_files,
            });
        }
        recoverable.sort_by(|a, b| a.session_id.cmp(&b.session_id));
        Ok(recoverable)
    }

    fn read_session_states(&self) -> Result<HashMap<String, SessionState>, JournalError> {
        let file = File::open(&self.path).map_err(|source| JournalError::Io {
            path: self.path.clone(),
            source,
        })?;
        let mut reader = BufReader::new(file);
        let mut states: HashMap<String, SessionState> = HashMap::new();
        let mut line = Vec::new();
        let mut line_number = 0;
        loop {
            line.clear();
            let bytes_read =
                reader
                    .read_until(b'\n', &mut line)
                    .map_err(|source| JournalError::Io {
                        path: self.path.clone(),
                        source,
                    })?;
            if bytes_read == 0 {
                break;
            }
            line_number += 1;
            if !line.ends_with(b"\n") {
                break;
            }
            line.pop();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            if line.iter().all(u8::is_ascii_whitespace) {
                continue;
            }
            let event: JournalEvent =
                serde_json::from_slice(&line).map_err(|source| JournalError::Json {
                    line: line_number,
                    source,
                })?;
            match event {
                JournalEvent::SessionStarted {
                    session_id,
                    session_tag,
                    destination_root,
                    ..
                } => {
                    if states.contains_key(&session_id) {
                        return Err(inconsistent(
                            line_number,
                            format!("session {session_id} started more than once"),
                        ));
                    }
                    states.insert(
                        session_id,
                        SessionState {
                            session_tag,
                            destination_root,
                            pending: BTreeMap::new(),
                            terminal_status: None,
                        },
                    );
                }
                JournalEvent::FileStarted {
                    session_id,
                    source_path,
                    destination_path,
                } => {
                    let state = states.get_mut(&session_id).ok_or_else(|| {
                        inconsistent(
                            line_number,
                            format!("file started for unknown session {session_id}"),
                        )
                    })?;
                    if state.terminal_status.is_some() {
                        return Err(inconsistent(
                            line_number,
                            format!("file started after session {session_id} finished"),
                        ));
                    }
                    // Copy retries can start a new destination after a race with
                    // another writer. Keep the latest attempt as the recovery target.
                    state.pending.insert(source_path, destination_path);
                }
                JournalEvent::FileFinished {
                    session_id,
                    source_path,
                } => {
                    let state = states.get_mut(&session_id).ok_or_else(|| {
                        inconsistent(
                            line_number,
                            format!("file finished for unknown session {session_id}"),
                        )
                    })?;
                    if state.terminal_status.is_some() {
                        return Err(inconsistent(
                            line_number,
                            format!("file finished after session {session_id} finished"),
                        ));
                    }
                    // Legacy journals emitted finishes for skipped files without a start.
                    state.pending.remove(&source_path);
                }
                JournalEvent::SessionFinished {
                    session_id, status, ..
                } => {
                    if !is_terminal_status(&status) {
                        return Err(inconsistent(
                            line_number,
                            format!("unknown terminal status {status:?}"),
                        ));
                    }
                    let state = states.get_mut(&session_id).ok_or_else(|| {
                        inconsistent(
                            line_number,
                            format!("unknown session {session_id} finished"),
                        )
                    })?;
                    if state.terminal_status.replace(status).is_some() {
                        return Err(inconsistent(
                            line_number,
                            format!("session {session_id} finished more than once"),
                        ));
                    }
                }
                JournalEvent::SessionStatusReconciled {
                    session_id, status, ..
                } => {
                    if !is_terminal_status(&status) {
                        return Err(inconsistent(
                            line_number,
                            format!("unknown reconciled terminal status {status:?}"),
                        ));
                    }
                    let state = states.get_mut(&session_id).ok_or_else(|| {
                        inconsistent(
                            line_number,
                            format!("status reconciled for unknown session {session_id}"),
                        )
                    })?;
                    if state.terminal_status.is_none() {
                        return Err(inconsistent(
                            line_number,
                            format!("session {session_id} status reconciled before it finished"),
                        ));
                    }
                    state.terminal_status = Some(status);
                }
            }
        }
        Ok(states)
    }

    #[cfg(test)]
    pub(crate) fn with_output(path: PathBuf, output: impl JournalOutput + 'static) -> Self {
        Self {
            path,
            writer: Mutex::new(Box::new(output)),
            poisoned: AtomicBool::new(false),
        }
    }
}

struct SessionState {
    session_tag: String,
    destination_root: PathBuf,
    pending: BTreeMap<PathBuf, PathBuf>,
    terminal_status: Option<String>,
}

fn inconsistent(line: usize, detail: String) -> JournalError {
    JournalError::Inconsistent { line, detail }
}

fn is_terminal_status(status: &str) -> bool {
    matches!(
        status,
        "completed" | "completed_with_errors" | "cancelled" | "failed"
    )
}

fn truncate_unterminated_tail(file: &File, path: &Path) -> Result<(), JournalError> {
    const CHUNK_SIZE: u64 = 8192;
    let len = file
        .metadata()
        .map_err(|source| JournalError::Io {
            path: path.to_path_buf(),
            source,
        })?
        .len();
    if len == 0 {
        return Ok(());
    }

    let mut reader = File::open(path).map_err(|source| JournalError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    reader
        .seek(SeekFrom::Start(len - 1))
        .map_err(|source| JournalError::Io {
            path: path.to_path_buf(),
            source,
        })?;
    let mut last_byte = [0];
    reader
        .read_exact(&mut last_byte)
        .map_err(|source| JournalError::Io {
            path: path.to_path_buf(),
            source,
        })?;
    if last_byte[0] == b'\n' {
        return Ok(());
    }

    let mut end = len;
    while end > 0 {
        let start = end.saturating_sub(CHUNK_SIZE);
        let mut chunk = vec![0; (end - start) as usize];
        reader
            .seek(SeekFrom::Start(start))
            .and_then(|_| reader.read_exact(&mut chunk))
            .map_err(|source| JournalError::Io {
                path: path.to_path_buf(),
                source,
            })?;
        if let Some(newline) = chunk.iter().rposition(|byte| *byte == b'\n') {
            file.set_len(start + newline as u64 + 1)
                .and_then(|_| file.sync_data())
                .map_err(|source| JournalError::Io {
                    path: path.to_path_buf(),
                    source,
                })?;
            return Ok(());
        }
        end = start;
    }

    file.set_len(0)
        .and_then(|_| file.sync_data())
        .map_err(|source| JournalError::Io {
            path: path.to_path_buf(),
            source,
        })
}

fn find_temp_files(destination: &Path, session_tag: &str) -> Result<Vec<PathBuf>, JournalError> {
    let Some(parent) = destination.parent() else {
        return Ok(Vec::new());
    };
    let name = destination
        .file_name()
        .map(|name| name.to_string_lossy())
        .unwrap_or_default();
    let prefix = format!(".{name}{TEMP_MARKER}{session_tag}-");
    let entries = match fs::read_dir(parent) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => {
            return Err(JournalError::Io {
                path: parent.to_path_buf(),
                source,
            })
        }
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|source| JournalError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
        if entry
            .file_type()
            .map(|kind| kind.is_file())
            .unwrap_or(false)
            && entry.file_name().to_string_lossy().starts_with(&prefix)
        {
            found.push(entry.path());
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn start(session_id: &str, tag: &str, destination_root: &Path) -> JournalEvent {
        JournalEvent::SessionStarted {
            session_id: session_id.into(),
            session_tag: tag.into(),
            destination_root: destination_root.to_path_buf(),
            started_at: "2026-11-08T10:00:00Z".into(),
        }
    }

    #[test]
    fn discovers_only_attributable_incomplete_temp_files_without_deleting_them() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("destination");
        let target_dir = root.join("2026/11 November/08");
        fs::create_dir_all(&target_dir).unwrap();
        let target = target_dir.join("a.arw");
        let own_temp = target_dir.join(".a.arw.rawimp-session-1-a.part");
        let other_temp = target_dir.join(".a.arw.rawimp-other-2-b.part");
        fs::write(&own_temp, b"partial").unwrap();
        fs::write(&other_temp, b"unrelated").unwrap();

        let journal = Journal::open(&temp.path().join("recovery.jsonl")).unwrap();
        journal
            .append(&start("session-1", "session-1", &root))
            .unwrap();
        journal
            .append(&JournalEvent::FileStarted {
                session_id: "session-1".into(),
                source_path: "/source/a.arw".into(),
                destination_path: target,
            })
            .unwrap();

        let recoverable = journal.recoverable_sessions().unwrap();
        assert_eq!(recoverable.len(), 1);
        assert_eq!(recoverable[0].pending_files.len(), 1);
        assert_eq!(recoverable[0].temp_files, vec![own_temp.clone()]);
        assert!(own_temp.exists());
        assert!(other_temp.exists());
    }

    #[test]
    fn terminal_error_sessions_keep_pending_files_discoverable_idempotently() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("destination");
        let target_dir = root.join("2026/11");
        fs::create_dir_all(&target_dir).unwrap();
        let target = target_dir.join("a.arw");
        let leftover = target_dir.join(".a.arw.rawimp-session-1-a.part");
        fs::write(&leftover, b"partial").unwrap();

        let journal = Journal::open(&temp.path().join("recovery.jsonl")).unwrap();
        journal
            .append(&start("session-1", "session-1", &root))
            .unwrap();
        journal
            .append(&JournalEvent::FileStarted {
                session_id: "session-1".into(),
                source_path: PathBuf::from("/source/a.arw"),
                destination_path: target,
            })
            .unwrap();
        journal
            .append(&JournalEvent::SessionFinished {
                session_id: "session-1".into(),
                status: "completed_with_errors".into(),
                ended_at: "2026-11-08T10:01:00Z".into(),
            })
            .unwrap();

        let first = journal.recoverable_sessions().unwrap();
        let second = journal.recoverable_sessions().unwrap();
        assert_eq!(first, second);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].pending_files.len(), 1);
        assert_eq!(first[0].temp_files, vec![leftover.clone()]);
        assert!(leftover.exists());
    }

    #[test]
    fn final_rename_without_finish_event_is_reported_without_mutation() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("destination");
        let target = root.join("a.arw");
        fs::create_dir_all(&root).unwrap();
        fs::write(&target, b"fully copied").unwrap();

        let journal = Journal::open(&temp.path().join("recovery.jsonl")).unwrap();
        journal.append(&start("crash", "crash", &root)).unwrap();
        journal
            .append(&JournalEvent::FileStarted {
                session_id: "crash".into(),
                source_path: PathBuf::from("/source/a.arw"),
                destination_path: target.clone(),
            })
            .unwrap();

        let first = journal.recoverable_sessions().unwrap();
        let second = journal.recoverable_sessions().unwrap();
        assert_eq!(first, second);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].pending_files.len(), 1);
        assert!(first[0].temp_files.is_empty());
        assert_eq!(fs::read(target).unwrap(), b"fully copied");
    }

    #[test]
    fn opening_truncates_a_torn_tail_before_accepting_new_events() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("recovery.jsonl");
        let first = serde_json::to_vec(&start("first", "first", temp.path())).unwrap();
        let mut bytes = first;
        bytes.push(b'\n');
        bytes.extend_from_slice(b"{\"event\":\"file_started\"");
        fs::write(&path, bytes).unwrap();

        let journal = Journal::open(&path).unwrap();
        assert_eq!(journal.recoverable_sessions().unwrap().len(), 1);
        journal
            .append(&start("second", "second", temp.path()))
            .unwrap();

        let reopened = Journal::open(&path).unwrap();
        let recoverable = reopened.recoverable_sessions().unwrap();
        assert_eq!(recoverable.len(), 2);
        assert_eq!(recoverable[0].session_id, "first");
        assert_eq!(recoverable[1].session_id, "second");
    }

    struct FailsDuringSync(Vec<u8>);

    impl Write for FailsDuringSync {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl JournalOutput for FailsDuringSync {
        fn sync_data(&self) -> io::Result<()> {
            Err(io::Error::other("injected sync failure"))
        }
    }

    #[test]
    fn failed_append_poisons_the_journal_instead_of_concatenating_records() {
        let journal = Journal::with_output(PathBuf::from("injected"), FailsDuringSync(Vec::new()));
        assert!(matches!(
            journal.append(&start("one", "one", Path::new("/destination"))),
            Err(JournalError::Io { .. })
        ));
        assert!(matches!(
            journal.append(&start("two", "two", Path::new("/destination"))),
            Err(JournalError::Poisoned { .. })
        ));
    }

    #[test]
    fn completed_sessions_are_not_reported_for_recovery() {
        let temp = tempfile::tempdir().unwrap();
        let journal = Journal::open(&temp.path().join("recovery.jsonl")).unwrap();
        journal.append(&start("done", "done", temp.path())).unwrap();
        journal
            .append(&JournalEvent::SessionFinished {
                session_id: "done".into(),
                status: "completed".into(),
                ended_at: "2026-11-08T10:01:00Z".into(),
            })
            .unwrap();
        assert!(journal.recoverable_sessions().unwrap().is_empty());
    }

    #[test]
    fn malformed_journal_line_is_reported() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("recovery.jsonl");
        fs::write(&path, b"not json\n").unwrap();
        let journal = Journal::open(&path).unwrap();
        assert!(matches!(
            journal.recoverable_sessions(),
            Err(JournalError::Json { line: 1, .. })
        ));
    }

    #[test]
    fn file_finished_for_unknown_session_is_reported() {
        let temp = tempfile::tempdir().unwrap();
        let journal = Journal::open(&temp.path().join("recovery.jsonl")).unwrap();
        journal
            .append(&JournalEvent::FileFinished {
                session_id: "missing".into(),
                source_path: PathBuf::from("/source/a.arw"),
            })
            .unwrap();
        assert!(matches!(
            journal.recoverable_sessions(),
            Err(JournalError::Inconsistent { line: 1, .. })
        ));
    }

    #[test]
    fn retry_start_updates_pending_target_and_skip_finishes_the_file() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("destination");
        let journal = Journal::open(&temp.path().join("recovery.jsonl")).unwrap();
        journal
            .append(&start("duplicate", "duplicate", &root))
            .unwrap();
        let source = PathBuf::from("/source/a.arw");
        journal
            .append(&JournalEvent::FileStarted {
                session_id: "duplicate".into(),
                source_path: source.clone(),
                destination_path: root.join("a.arw"),
            })
            .unwrap();
        let retry_target = root.join("a-1.arw");
        journal
            .append(&JournalEvent::FileStarted {
                session_id: "duplicate".into(),
                source_path: source.clone(),
                destination_path: retry_target.clone(),
            })
            .unwrap();
        let pending = journal.recoverable_sessions().unwrap();
        assert_eq!(pending[0].pending_files[0].destination_path, retry_target);

        journal
            .append(&JournalEvent::FileFinished {
                session_id: "duplicate".into(),
                source_path: source,
            })
            .unwrap();
        journal
            .append(&JournalEvent::SessionFinished {
                session_id: "duplicate".into(),
                status: "completed".into(),
                ended_at: "2026-11-08T10:01:00Z".into(),
            })
            .unwrap();
        assert!(journal.recoverable_sessions().unwrap().is_empty());
    }

    #[test]
    fn terminal_history_reconciliation_is_idempotent_and_corrects_status() {
        let temp = tempfile::tempdir().unwrap();
        let journal = Journal::open(&temp.path().join("recovery.jsonl")).unwrap();
        journal
            .append(&start("crash-window", "crash-window", temp.path()))
            .unwrap();
        journal
            .append(&start("sync-failure", "sync-failure", temp.path()))
            .unwrap();
        journal
            .append(&JournalEvent::SessionFinished {
                session_id: "sync-failure".into(),
                status: "completed".into(),
                ended_at: "2026-11-08T10:01:00Z".into(),
            })
            .unwrap();

        let history = vec![
            (
                "crash-window".into(),
                "completed".into(),
                "2026-11-08T10:01:00Z".into(),
            ),
            (
                "sync-failure".into(),
                "completed_with_errors".into(),
                "2026-11-08T10:02:00Z".into(),
            ),
        ];
        assert_eq!(journal.reconcile_terminal_sessions(&history).unwrap(), 2);
        assert_eq!(journal.reconcile_terminal_sessions(&history).unwrap(), 0);

        let states = journal.read_session_states().unwrap();
        assert_eq!(
            states["crash-window"].terminal_status.as_deref(),
            Some("completed")
        );
        assert_eq!(
            states["sync-failure"].terminal_status.as_deref(),
            Some("completed_with_errors")
        );
        assert!(journal.recoverable_sessions().unwrap().is_empty());
    }
}
