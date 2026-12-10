//! Synthetic, repeatable import benchmark.
//!
//! Run from the repository root, for example:
//!
//! ```sh
//! cargo run --release -p raw-importer-core --example performance -- \
//!   --workload small --workers 1,2,4,8 --repeat 5
//! ```
//!
//! See `BENCHMARKING.md` for the workloads and how to read the output.

use std::error::Error;
use std::fs::{self, File, OpenOptions};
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
const KIB: u64 = 1024;
const MIB: u64 = 1024 * KIB;

struct Options {
    workload: String,
    files: usize,
    size_pattern: Vec<u64>,
    workers: Vec<u8>,
    repeat: usize,
    warmup: usize,
    history_rows: Vec<usize>,
    sync_probe: usize,
}

/// Wall-clock phases of one import run.
struct RunTimes {
    scan: Duration,
    preparation: Duration,
    transfer: Duration,
    finalizing: Duration,
    total: Duration,
}

/// A summary phase name and the function selecting it from a run.
type PhaseSelector = (&'static str, fn(&RunTimes) -> Duration);

struct Stats {
    median: f64,
    min: f64,
    max: f64,
    mean: f64,
    stddev: Option<f64>,
}

fn main() -> Result<(), Box<dyn Error>> {
    let options = parse_options()?;
    let sizes = (0..options.files)
        .map(|index| options.size_pattern[index % options.size_pattern.len()])
        .collect::<Vec<_>>();
    let total_bytes = sizes
        .iter()
        .try_fold(0_u64, |total, size| total.checked_add(*size))
        .ok_or("total fixture size exceeds u64")?;
    let root = tempdir()?;
    let source = root.path().join("source");

    let fixture_started = Instant::now();
    create_fixture(&source, &sizes)?;
    let fixture_time = fixture_started.elapsed();

    println!("Synthetic RAW Importer performance run");
    println!(
        "OS/architecture: {}/{}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    println!(
        "Workload: {}; files: {}; total payload: {} B; size pattern (B): {:?}",
        options.workload, options.files, total_bytes, options.size_pattern
    );
    println!(
        "Workers: {:?}; measured repetitions: {}; discarded warm-up rounds: {}",
        options.workers, options.repeat, options.warmup
    );
    println!("Fixture generation: {} ms", millis(fixture_time));
    println!("Fixture root (removed on exit): {}", root.path().display());
    println!(
        "Note: the source fixture is freshly written and usually cached, so transfer \
         measures destination writes and syncs, not card reads. Set TMPDIR to a \
         directory on a real disk; tmpfs makes sync timings meaningless."
    );
    println!();
    println!("CSV,workload,workers,run,scan_ms,preparation_ms,transfer_ms,finalizing_ms,total_ms");

    let mut run_counter = 0_usize;
    for _ in 0..options.warmup {
        for &workers in &options.workers {
            run_counter += 1;
            run_import(&source, root.path(), options.files, workers, run_counter)?;
        }
    }

    // Rounds are interleaved across worker counts so that slow drift (thermal
    // state, background I/O) does not bias one worker count.
    let mut samples = options
        .workers
        .iter()
        .map(|&workers| (workers, Vec::new()))
        .collect::<Vec<(u8, Vec<RunTimes>)>>();
    for round in 1..=options.repeat {
        for (workers, runs) in samples.iter_mut() {
            run_counter += 1;
            let times = run_import(&source, root.path(), options.files, *workers, run_counter)?;
            println!(
                "CSV,{},{},{},{:.3},{:.3},{:.3},{:.3},{:.3}",
                options.workload,
                workers,
                round,
                ms(times.scan),
                ms(times.preparation),
                ms(times.transfer),
                ms(times.finalizing),
                ms(times.total)
            );
            runs.push(times);
        }
    }

    println!();
    println!("Summary (ms unless noted; stddev is the sample standard deviation)");
    println!("workers | phase       |   median |      min |      max |     mean |   stddev");
    for (workers, runs) in &samples {
        let phases: [PhaseSelector; 5] = [
            ("scan", |t| t.scan),
            ("preparation", |t| t.preparation),
            ("transfer", |t| t.transfer),
            ("finalizing", |t| t.finalizing),
            ("total", |t| t.total),
        ];
        for (name, select) in phases {
            let values = runs.iter().map(|t| ms(select(t))).collect::<Vec<_>>();
            print_stats_row(&workers.to_string(), name, &stats(&values));
        }
        let transfer = stats(&runs.iter().map(|t| ms(t.transfer)).collect::<Vec<_>>());
        let seconds = (transfer.median / 1_000.0).max(f64::EPSILON);
        println!(
            "{:>7} | throughput  | {:.1} files/s, {:.2} MB/s (median transfer)",
            workers,
            options.files as f64 / seconds,
            total_bytes as f64 / 1_000_000.0 / seconds
        );
    }

    if !options.history_rows.is_empty() {
        println!();
        println!("Separate transactional history write (one session, N file rows)");
        println!("rows    | phase       |   median |      min |      max |     mean |   stddev");
        for &rows in &options.history_rows {
            let mut values = Vec::with_capacity(options.repeat);
            for run in 0..options.repeat {
                values.push(ms(history_write(root.path(), &source, rows, run)?));
            }
            print_stats_row(&rows.to_string(), "history", &stats(&values));
        }
    }

    if options.sync_probe > 0 {
        println!();
        sync_probe(root.path(), options.sync_probe)?;
    }
    Ok(())
}

fn run_import(
    source: &Path,
    root: &Path,
    files: usize,
    workers: u8,
    run: usize,
) -> Result<RunTimes, Box<dyn Error>> {
    let run_root = root.join(format!("run-{run:04}"));
    fs::create_dir_all(&run_root)?;
    let destination = run_root.join("destination");
    let settings = Settings {
        parallelism: Parallelism::Manual(workers),
        ..Settings::default()
    };
    let session = ImportSession::new(SessionPaths {
        history_db: run_root.join("import-history.sqlite"),
        journal: run_root.join("import-journal.jsonl"),
    });

    let scan_started = Instant::now();
    session.scan(source, &destination, settings)?;
    let scan = scan_started.elapsed();

    let (sender, receiver) = mpsc::channel::<(Instant, SessionSnapshot)>();
    let import_started = Instant::now();
    let session_id = session.start_import(move |snapshot| {
        let _ = sender.send((Instant::now(), snapshot));
    })?;

    let mut transfer_started = None;
    let mut finalizing_started = None;
    let terminal = loop {
        let (observed_at, snapshot) = receiver.recv()?;
        if snapshot.state == ImportState::Importing && transfer_started.is_none() {
            transfer_started = Some(observed_at);
        }
        if snapshot.state == ImportState::Finalizing && finalizing_started.is_none() {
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

    let transfer_started = transfer_started.ok_or("import did not report an Importing state")?;
    let finalizing_started =
        finalizing_started.ok_or("import did not report a Finalizing state")?;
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
        || result.progress.imported != files as u64
    {
        return Err("synthetic import did not complete successfully".into());
    }
    let times = RunTimes {
        scan,
        preparation: transfer_started.duration_since(import_started),
        transfer: finalizing_started.duration_since(transfer_started),
        finalizing: terminal.0.duration_since(finalizing_started),
        total: terminal.0.duration_since(import_started),
    };
    drop(session);
    // Free the payload between runs. The import thread may still hold the
    // history database and journal briefly after the terminal snapshot (on
    // Windows those cannot be deleted while open), so they are left for the
    // temporary root's removal on exit. Failures are reported, not hidden.
    if let Err(error) = fs::remove_dir_all(run_root.join("destination")) {
        eprintln!("warning: could not remove run {run} destination: {error}");
    }
    Ok(times)
}

fn history_write(
    root: &Path,
    source: &Path,
    rows: usize,
    run: usize,
) -> Result<Duration, Box<dyn Error>> {
    let destination = root.join("history-destination");
    let history_files = (0..rows)
        .map(|index| HistoryFile {
            source_path: source.join(format!("file-{index:06}.arw")),
            destination_path: Some(destination.join(format!("file-{index:06}.arw"))),
            file_size: Some(64),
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
        session_id: format!("synthetic-history-benchmark-{rows}-{run}"),
        started_at: "2026-01-01T00:00:00Z".into(),
        ended_at: Some("2026-01-01T00:00:01Z".into()),
        source_path: source.to_path_buf(),
        destination_path: destination,
        status: "completed".into(),
        total_files: rows as u64,
        imported_files: rows as u64,
        skipped_files: 0,
        failed_files: 0,
        bytes_total: rows as u64 * 64,
        bytes_done: rows as u64 * 64,
        settings_json: "{}".into(),
    };
    let database = root.join(format!("bulk-history-{rows}-{run}.sqlite"));
    let mut history = HistoryStore::open(&database)?;
    let started = Instant::now();
    history.record_session(&history_session, &history_files)?;
    Ok(started.elapsed())
}

/// Times the same std durability calls the importer issues per file, in
/// isolation: `File::sync_all` on a freshly written file, `sync_all` on its
/// directory (Unix only, as in `platform::sync_dir`) and `File::sync_data`
/// after appending one line to a journal-like file. On Apple platforms the
/// standard library implements both calls with `F_FULLFSYNC`.
fn sync_probe(root: &Path, operations: usize) -> Result<(), Box<dyn Error>> {
    let dir = root.join("sync-probe");
    fs::create_dir_all(&dir)?;
    let mut file_sync = Vec::with_capacity(operations);
    #[cfg(unix)]
    let mut dir_sync = Vec::with_capacity(operations);
    let mut journal_sync = Vec::with_capacity(operations);
    let mut journal = OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("journal.jsonl"))?;
    for index in 0..operations {
        let mut file = File::create(dir.join(format!("probe-{index:06}.tmp")))?;
        file.write_all(&[0x5a; 64])?;
        let started = Instant::now();
        file.sync_all()?;
        file_sync.push(ms(started.elapsed()));

        #[cfg(unix)]
        {
            let started = Instant::now();
            File::open(&dir)?.sync_all()?;
            dir_sync.push(ms(started.elapsed()));
        }

        journal.write_all(b"{\"event\":\"probe\"}\n")?;
        let started = Instant::now();
        journal.sync_data()?;
        journal_sync.push(ms(started.elapsed()));
    }
    println!("Durability probe ({operations} operations each, ms per call)");
    println!("call    | phase       |   median |      min |      max |     mean |   stddev");
    print_stats_row("file", "sync_all", &stats(&file_sync));
    #[cfg(unix)]
    print_stats_row("dir", "sync_all", &stats(&dir_sync));
    #[cfg(not(unix))]
    println!("    dir | sync_all    | n/a (directory sync is a no-op on this platform)");
    print_stats_row("journal", "sync_data", &stats(&journal_sync));
    Ok(())
}

fn create_fixture(source: &Path, sizes: &[u64]) -> Result<(), Box<dyn Error>> {
    fs::create_dir_all(source)?;
    let buffer = [0x5a; BUFFER_SIZE];
    for (index, size) in sizes.iter().enumerate() {
        let path: PathBuf = source.join(format!("file-{index:06}.arw"));
        let mut file = File::create(path)?;
        let mut remaining = *size;
        while remaining > 0 {
            let count = remaining.min(buffer.len() as u64) as usize;
            file.write_all(&buffer[..count])?;
            remaining -= count as u64;
        }
    }
    Ok(())
}

fn stats(values: &[f64]) -> Stats {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let count = sorted.len();
    let median = if count.is_multiple_of(2) {
        (sorted[count / 2 - 1] + sorted[count / 2]) / 2.0
    } else {
        sorted[count / 2]
    };
    let mean = sorted.iter().sum::<f64>() / count as f64;
    let stddev = (count >= 2).then(|| {
        let squares: f64 = sorted.iter().map(|value| (value - mean).powi(2)).sum();
        (squares / (count - 1) as f64).sqrt()
    });
    Stats {
        median,
        min: sorted[0],
        max: sorted[count - 1],
        mean,
        stddev,
    }
}

fn print_stats_row(label: &str, phase: &str, stats: &Stats) {
    let stddev = stats
        .stddev
        .map_or_else(|| "n/a".to_string(), |value| format!("{value:.3}"));
    println!(
        "{label:>7} | {phase:<11} | {:>8.3} | {:>8.3} | {:>8.3} | {:>8.3} | {stddev:>8}",
        stats.median, stats.min, stats.max, stats.mean
    );
}

fn parse_options() -> Result<Options, Box<dyn Error>> {
    let mut options = preset("small")?;
    let mut files = None;
    let mut bytes_per_file = None;
    let mut workers = None;
    let mut repeat = None;
    let mut warmup = None;
    let mut history_rows = None;
    let mut sync_probe = None;
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        if flag == "--help" || flag == "-h" {
            println!(
                "Usage: performance [--workload small|many-small|mixed|large] [--files N] \
                 [--bytes-per-file N] [--workers 1,2,4,8] [--repeat N] [--warmup N] \
                 [--history-rows 1000,10000] [--sync-probe N]"
            );
            std::process::exit(0);
        }
        let value = args
            .next()
            .ok_or("expected a value after benchmark option")?;
        match flag.as_str() {
            "--workload" => options = preset(&value)?,
            "--files" => files = Some(value.parse()?),
            "--bytes-per-file" => bytes_per_file = Some(value.parse()?),
            "--workers" => workers = Some(parse_list::<u8>(&value)?),
            "--repeat" => repeat = Some(value.parse()?),
            "--warmup" => warmup = Some(value.parse()?),
            "--history-rows" => history_rows = Some(parse_list::<usize>(&value)?),
            "--sync-probe" => sync_probe = Some(value.parse()?),
            _ => return Err(format!("unknown benchmark option: {flag}").into()),
        }
    }
    if let Some(files) = files {
        options.files = files;
        options.workload = "custom".into();
    }
    if let Some(bytes) = bytes_per_file {
        options.size_pattern = vec![bytes];
        options.workload = "custom".into();
    }
    if let Some(workers) = workers {
        options.workers = workers;
    }
    if let Some(repeat) = repeat {
        options.repeat = repeat;
    }
    if let Some(warmup) = warmup {
        options.warmup = warmup;
    }
    if let Some(rows) = history_rows {
        options.history_rows = rows;
    }
    if let Some(probe) = sync_probe {
        options.sync_probe = probe;
    }
    if options.files == 0 || options.repeat == 0 {
        return Err("--files and --repeat must be positive".into());
    }
    if options.workers.is_empty() || options.workers.iter().any(|w| !(1..=8).contains(w)) {
        return Err("--workers must list values between 1 and 8".into());
    }
    if options.history_rows.contains(&0) {
        return Err("--history-rows values must be positive".into());
    }
    Ok(options)
}

/// Predefined workloads. Payloads are repeated bytes, not camera RAW data.
fn preset(name: &str) -> Result<Options, Box<dyn Error>> {
    let (files, size_pattern, repeat) = match name {
        "small" => (1_000, vec![64], 5),
        "many-small" => (10_000, vec![64], 3),
        // 400 files cycling through four sizes: about 452 MiB in total.
        "mixed" => (400, vec![64, 16 * KIB, 512 * KIB, 4 * MIB], 5),
        // Four 256 MiB files: 1 GiB in total.
        "large" => (4, vec![256 * MIB], 3),
        _ => return Err(format!("unknown workload: {name}").into()),
    };
    Ok(Options {
        workload: name.to_string(),
        files,
        size_pattern,
        workers: vec![4],
        repeat,
        warmup: 1,
        history_rows: Vec::new(),
        sync_probe: 0,
    })
}

fn parse_list<T: std::str::FromStr>(value: &str) -> Result<Vec<T>, Box<dyn Error>>
where
    T::Err: Error + 'static,
{
    value
        .split(',')
        .map(|item| item.trim().parse::<T>().map_err(Into::into))
        .collect()
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1_000.0
}

fn millis(duration: Duration) -> u128 {
    duration.as_millis()
}
