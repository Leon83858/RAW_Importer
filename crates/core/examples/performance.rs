use std::error::Error;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use raw_importer_core::engine::Parallelism;
use raw_importer_core::engine::RunEnd;
use raw_importer_core::history::{HistoryFile, HistorySession, HistoryStore};
use raw_importer_core::session::{ImportSession, SessionPaths, SessionSnapshot};
use raw_importer_core::settings::Settings;
use raw_importer_core::state::ImportState;
use tempfile::tempdir;

const BUFFER_SIZE: usize = 64 * 1024;
const DEFAULT_FILES: usize = 1_000;
const DEFAULT_FILE_BYTES: u64 = 64;
const DEFAULT_WORKERS: u8 = 4;

struct Options {
    files: usize,
    file_bytes: u64,
    workers: u8,
}

fn main() -> Result<(), Box<dyn Error>> {
    let options = parse_options()?;
    let total_bytes = u64::try_from(options.files)?
        .checked_mul(options.file_bytes)
        .ok_or("total fixture size exceeds u64")?;
    let root = tempdir()?;
    let source = root.path().join("source");
    let destination = root.path().join("destination");

    let fixture_started = Instant::now();
    create_fixture(&source, options.files, options.file_bytes)?;
    let fixture_time = fixture_started.elapsed();

    let settings = Settings {
        parallelism: Parallelism::Manual(options.workers),
        ..Settings::default()
    };
    let session = ImportSession::new(SessionPaths {
        history_db: root.path().join("import-history.sqlite"),
        journal: root.path().join("import-journal.jsonl"),
    });

    let scan_started = Instant::now();
    session.scan(&source, &destination, settings)?;
    let scan_time = scan_started.elapsed();

    let (sender, receiver) = mpsc::channel::<(Instant, SessionSnapshot)>();
    let import_started = Instant::now();
    let session_id = session.start_import(move |snapshot| {
        let _ = sender.send((Instant::now(), snapshot));
    })?;

    let mut transfer_started = None;
    let mut finalizing_started = None;
    let mut transfer_time = None;
    let terminal = loop {
        let (observed_at, snapshot) = receiver.recv()?;
        if snapshot.state == ImportState::Importing && transfer_started.is_none() {
            transfer_started = Some(observed_at);
        }
        if snapshot.state == ImportState::Finalizing && finalizing_started.is_none() {
            let started = transfer_started.ok_or("import did not report an Importing state")?;
            let elapsed = observed_at.duration_since(started);
            transfer_time = Some(elapsed);
            finalizing_started = Some(observed_at);
        }
        if matches!(
            snapshot.state,
            ImportState::Completed
                | ImportState::CompletedWithErrors
                | ImportState::Cancelled
                | ImportState::Failed
        ) {
            break (observed_at, snapshot);
        }
    };

    let finalizing_time = finalizing_started
        .map(|started| terminal.0.duration_since(started))
        .ok_or("import did not report a Finalizing state")?;
    let total_import_time = terminal.0.duration_since(import_started);
    let result = terminal
        .1
        .result
        .as_ref()
        .ok_or("terminal import snapshot did not include a result")?;
    if result.session_id != session_id {
        return Err("terminal snapshot session ID did not match the started import".into());
    }
    if result.end != RunEnd::Completed
        || !result.failures.is_empty()
        || result.progress.imported != options.files as u64
    {
        return Err("synthetic import did not complete successfully".into());
    }

    let history_files = (0..options.files)
        .map(|index| HistoryFile {
            source_path: source.join(format!("file-{index:06}.arw")),
            destination_path: Some(destination.join(format!("file-{index:06}.arw"))),
            file_size: Some(options.file_bytes),
            outcome: "imported".into(),
            error_code: None,
            detail: None,
            detection_method: None,
            hash_cache_used: false,
            sha256: None,
            hash_algorithm_version: None,
            duplicate_status: None,
        })
        .collect::<Vec<_>>();
    let history_session = HistorySession {
        session_id: "synthetic-history-benchmark".into(),
        started_at: "2026-01-01T00:00:00Z".into(),
        ended_at: Some("2026-01-01T00:00:01Z".into()),
        source_path: source.clone(),
        destination_path: destination.clone(),
        status: "completed".into(),
        total_files: options.files as u64,
        imported_files: options.files as u64,
        skipped_files: 0,
        failed_files: 0,
        bytes_total: total_bytes,
        bytes_done: total_bytes,
        settings_json: "{}".into(),
    };
    let mut history = HistoryStore::open(&root.path().join("bulk-history.sqlite"))?;
    let history_started = Instant::now();
    history.record_session(&history_session, &history_files)?;
    let history_time = history_started.elapsed();

    println!("Synthetic RAW Importer performance run");
    println!(
        "OS/architecture: {}/{}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    println!(
        "Fixture: {} files × {} B; workers: {}",
        options.files, options.file_bytes, options.workers
    );
    println!("Fixture generation: {} ms", millis(fixture_time));
    println!("Scan and planning: {} ms", millis(scan_time));
    println!(
        "Import preparation: {} ms",
        millis(transfer_started.unwrap().duration_since(import_started))
    );
    println!("File transfer: {} ms", millis(transfer_time.unwrap()));
    println!(
        "Finalizing to terminal state: {} ms",
        millis(finalizing_time)
    );
    println!("Import total: {} ms", millis(total_import_time));
    println!(
        "Separate bulk history write: {} ms ({} file rows)",
        millis(history_time),
        options.files
    );
    println!("Imported files: {}", result.progress.imported);
    println!("Fixture root (removed on exit): {}", root.path().display());
    Ok(())
}

fn create_fixture(source: &Path, files: usize, file_bytes: u64) -> Result<(), Box<dyn Error>> {
    fs::create_dir_all(source)?;
    let buffer = [0x5a; BUFFER_SIZE];
    for index in 0..files {
        let path: PathBuf = source.join(format!("file-{index:06}.arw"));
        let mut file = File::create(path)?;
        let mut remaining = file_bytes;
        while remaining > 0 {
            let count = remaining.min(buffer.len() as u64) as usize;
            file.write_all(&buffer[..count])?;
            remaining -= count as u64;
        }
    }
    Ok(())
}

fn parse_options() -> Result<Options, Box<dyn Error>> {
    let mut options = Options {
        files: DEFAULT_FILES,
        file_bytes: DEFAULT_FILE_BYTES,
        workers: DEFAULT_WORKERS,
    };
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        if flag == "--help" || flag == "-h" {
            println!("Usage: performance [--files N] [--bytes-per-file N] [--workers 1..8]");
            std::process::exit(0);
        }
        let value = args
            .next()
            .ok_or("expected a value after benchmark option")?;
        match flag.as_str() {
            "--files" => options.files = value.parse()?,
            "--bytes-per-file" => options.file_bytes = value.parse()?,
            "--workers" => options.workers = value.parse()?,
            _ => return Err(format!("unknown benchmark option: {flag}").into()),
        }
    }
    if options.files == 0 || !(1..=8).contains(&options.workers) {
        return Err("--files must be positive and --workers must be between 1 and 8".into());
    }
    Ok(options)
}

fn millis(duration: Duration) -> u128 {
    duration.as_millis()
}
