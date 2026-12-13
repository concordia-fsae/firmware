use std::fs::{File, OpenOptions, create_dir_all, metadata, read_dir, remove_file, rename};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use bytes::Bytes;
use chrono::Local;
use flate2::Compression;
use flate2::write::GzEncoder;
use influxdb2::Client as InfluxClient;
use influxdb2::ClientBuilder as InfluxClientBuilder;
use tar::Builder;
use tokio::runtime::{Builder as TokioRuntimeBuilder, Runtime};

use crate::{JsonRecord, LineProtocolRecord, LogRecord, TerminalRecord};

#[derive(clap::Args, Debug)]
pub struct LogOptions {
    #[arg(long, short, default_value_t = false)]
    quiet: bool,

    #[arg(long, short, default_value_t = false)]
    json: bool,

    #[arg(long = "tmp-dir")]
    tmp_dir: Option<PathBuf>,

    #[arg(long = "log-dir")]
    log_dir: Option<PathBuf>,

    #[arg(long = "log-mins", default_value_t = 15)]
    log_rollover: u32,

    #[arg(long = "log-size", default_value_t = 250000)]
    log_size: u64,

    #[arg(long = "log-to-influx", default_value_t = false)]
    log_to_influx: bool,

    #[arg(long = "influx-url", default_value = "http://localhost:8086")]
    influx_url: String,

    #[arg(long = "influx-token")]
    influx_token: Option<String>,

    #[arg(long = "influx-org")]
    influx_org: Option<String>,

    #[arg(long = "influx-bucket")]
    influx_bucket: Option<String>,

    #[arg(long = "influx-batch-size", default_value_t = 5_000)]
    influx_batch_size: usize,

    #[arg(long = "influx-batch-bytes", default_value_t = 4 * 1024 * 1024)]
    influx_batch_bytes: usize,

    #[arg(long = "influx-flush-ms", default_value_t = 1_000)]
    influx_flush_ms: u64,
}

impl LogOptions {
    pub fn status_enabled(&self) -> bool {
        !self.quiet && !self.json
    }
}

#[derive(Clone)]
struct LogConfig {
    dir: PathBuf,
    tmp: PathBuf,
    label: String,
    max_bytes: u64,
    max_age: Duration,
    status_enabled: bool,
}

struct BusLog {
    opened_at: Instant,
    current_size: u64,
    writer: BufWriter<File>,
    path: PathBuf,
}

#[derive(Clone)]
struct InfluxLogConfig {
    url: String,
    token: String,
    org: String,
    bucket: String,
    batch_size: usize,
    batch_bytes: usize,
    flush_interval: Duration,
    recovery: Option<LogConfig>,
    status_enabled: bool,
}

enum LogBackend {
    File(LogConfig),
    Influx(InfluxLogConfig),
}

enum TerminalFormat {
    Text,
    Json,
}

impl TerminalFormat {
    fn emit(&self, record: &LogRecord) {
        match self {
            Self::Text => println!("{}", TerminalRecord::from(record)),
            Self::Json => match serde_json::to_string(&JsonRecord::from(record)) {
                Ok(json) => println!("{json}"),
                Err(e) => eprintln!("log: could not serialize JSON record: {e}"),
            },
        }
    }
}

pub struct LogOutputs {
    terminal: Option<TerminalFormat>,
    writer: Option<Sender<LogRecord>>,
    status_enabled: bool,
}

impl LogOutputs {
    pub fn open(options: &LogOptions, bus_label: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let status_enabled = options.status_enabled();
        let terminal = (!options.quiet).then_some(if options.json {
            TerminalFormat::Json
        } else {
            TerminalFormat::Text
        });
        let writer = build_log_backend(options, bus_label)?.and_then(|backend| {
            let (tx, rx) = channel();
            match thread::Builder::new()
                .name("can-log-writer".into())
                .spawn(move || run_log_worker(backend, rx))
            {
                Ok(_) => Some(tx),
                Err(e) => {
                    eprintln!("log: failed to start writer thread: {e}");
                    None
                }
            }
        });
        Ok(Self {
            terminal,
            writer,
            status_enabled,
        })
    }

    pub fn is_enabled(&self) -> bool {
        self.terminal.is_some() || self.writer.is_some()
    }

    pub fn status_enabled(&self) -> bool {
        self.status_enabled
    }

    pub fn write(&self, record: LogRecord) {
        if let Some(terminal) = &self.terminal {
            terminal.emit(&record);
        }
        if let Some(writer) = &self.writer {
            if writer.send(record).is_err() {
                eprintln!("log: writer thread stopped; failed to enqueue record");
            }
        }
    }
}

fn build_file_log_config(args: &LogOptions, bus_label: &str) -> Option<LogConfig> {
    args.log_dir.as_ref().map(|dir| LogConfig {
        dir: dir.clone(),
        tmp: args
            .tmp_dir
            .clone()
            .expect("tmp folder must be specified when logging"),
        label: bus_label.to_string(),
        max_age: Duration::from_secs((args.log_rollover * 60).into()),
        max_bytes: args.log_size,
        status_enabled: args.status_enabled(),
    })
}

fn build_log_backend(
    args: &LogOptions,
    bus_label: &str,
) -> Result<Option<LogBackend>, Box<dyn std::error::Error>> {
    if !args.log_to_influx {
        return Ok(build_file_log_config(args, bus_label).map(LogBackend::File));
    }

    let token = args.influx_token.clone().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "--log-to-influx requires --influx-token",
        )
    })?;
    let org = args.influx_org.clone().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "--log-to-influx requires --influx-org",
        )
    })?;
    let bucket = args.influx_bucket.clone().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "--log-to-influx requires --influx-bucket",
        )
    })?;

    Ok(Some(LogBackend::Influx(InfluxLogConfig {
        url: args.influx_url.clone(),
        token,
        org,
        bucket,
        batch_size: args.influx_batch_size,
        batch_bytes: args.influx_batch_bytes,
        flush_interval: Duration::from_millis(args.influx_flush_ms.max(1)),
        recovery: build_file_log_config(args, bus_label),
        status_enabled: args.status_enabled(),
    })))
}

struct LogManager {
    cfg: Option<LogConfig>,
    global_log: Option<BusLog>,
}

impl LogManager {
    fn new(cfg: Option<LogConfig>) -> Self {
        Self {
            cfg,
            global_log: None,
        }
    }

    fn recover_uncompressed_logs(&self) {
        let Some(cfg) = &self.cfg else {
            return;
        };

        match find_uncompressed_logs(&cfg.tmp) {
            Ok(paths) => {
                if cfg.status_enabled && !paths.is_empty() {
                    eprintln!(
                        "log: startup: found {} uncompressed logs; compressing...",
                        paths.len()
                    );
                }
                for path in paths {
                    spawn_compression(path, cfg.clone());
                }
            }
            Err(e) => eprintln!(
                "log: startup: failed to enumerate '{}': {e}",
                cfg.dir.display()
            ),
        }
    }

    fn write_line(&mut self, record: LineProtocolRecord) {
        let line = record.as_str();
        let Some(cfg) = self.cfg.clone() else {
            return;
        };

        if self.ensure_log_ready(&cfg).is_err() {
            return;
        }

        if let Some(log) = self.global_log.as_mut() {
            if let Err(e) = writeln!(log.writer, "{line}") {
                eprintln!("log: write failed for single log: {e}");
                self.global_log = None;
            } else {
                log.current_size = log.current_size.saturating_add((line.len() + 1) as u64);
            }
        }
    }

    fn ensure_log_ready(&mut self, cfg: &LogConfig) -> Result<(), ()> {
        let old_path = self.global_log.as_ref().map(|log| log.path.clone());
        let need_open = match self.global_log.as_ref() {
            None => {
                if cfg.status_enabled {
                    eprintln!("log: creating new log...");
                }
                true
            }
            Some(log) => should_roll(log, cfg),
        };

        if !need_open {
            return Ok(());
        }

        if let Some(log) = &self.global_log {
            if cfg.status_enabled {
                print_roll_reason(log, cfg);
            }
        }

        self.global_log = match open_bus_log(&cfg.tmp, &cfg.label, cfg.status_enabled) {
            Ok(log) => Some(log),
            Err(e) => {
                eprintln!("log: failed to open global log: {e}");
                return Err(());
            }
        };

        if let Some(path) = old_path {
            spawn_compression(path, cfg.clone());
        }

        Ok(())
    }
}

fn run_log_worker(backend: LogBackend, rx: Receiver<LogRecord>) {
    // Threads inherit SCHED_FIFO from systemd. Keep filesystem and Influx work
    // at the normal scheduler priority so it cannot compete with CAN receive.
    let normal_priority = libc::sched_param { sched_priority: 0 };
    if unsafe { libc::sched_setscheduler(0, libc::SCHED_OTHER, &normal_priority) } == -1 {
        eprintln!(
            "log: cannot switch writer to normal scheduling: {}",
            std::io::Error::last_os_error()
        );
        return;
    }

    match backend {
        LogBackend::File(cfg) => run_file_log_worker(cfg, rx),
        LogBackend::Influx(cfg) => run_influx_log_worker(cfg, rx),
    }
}

fn run_file_log_worker(cfg: LogConfig, rx: Receiver<LogRecord>) {
    let mut manager = LogManager::new(Some(cfg));
    manager.recover_uncompressed_logs();
    while let Ok(record) = rx.recv() {
        manager.write_line(LineProtocolRecord::from(&record));
    }
}

struct DirectInfluxLogWriter {
    rt: Runtime,
    client: InfluxClient,
    bucket: String,
    spool: Option<FailedInfluxSpoolWriter>,
    batch_size: usize,
    batch_bytes: usize,
    flush_interval: Duration,
    last_flush: Instant,
    body_capacity: usize,
    body: Vec<u8>,
    count: usize,
    failed_batches: Vec<Bytes>,
    failed_count: usize,
    failed_bytes: usize,
    written: usize,
    spooled: usize,
    last_report: Instant,
    status_enabled: bool,
}

const FAILED_INFLUX_SPOOL_IDLE_CLOSE: Duration = Duration::from_secs(5);

impl DirectInfluxLogWriter {
    fn new(cfg: &InfluxLogConfig) -> Result<Self, Box<dyn std::error::Error>> {
        let rt = TokioRuntimeBuilder::new_current_thread()
            .enable_all()
            .build()?;
        let client = InfluxClientBuilder::new(&cfg.url, &cfg.org, &cfg.token).build()?;
        let batch_size = cfg.batch_size.max(1);
        let batch_bytes = cfg.batch_bytes.max(1);
        let flush_interval = cfg.flush_interval.max(Duration::from_millis(1));
        let body_capacity = batch_bytes.min(batch_size.saturating_mul(160).max(1));
        Ok(Self {
            rt,
            client,
            bucket: cfg.bucket.clone(),
            spool: cfg.recovery.clone().map(FailedInfluxSpoolWriter::new),
            batch_size,
            batch_bytes,
            flush_interval,
            last_flush: Instant::now(),
            body_capacity,
            body: Vec::with_capacity(body_capacity),
            count: 0,
            failed_batches: Vec::new(),
            failed_count: 0,
            failed_bytes: 0,
            written: 0,
            spooled: 0,
            last_report: Instant::now(),
            status_enabled: cfg.status_enabled,
        })
    }

    fn push_line(&mut self, record: LineProtocolRecord) {
        let line = record.as_str();
        let next_len = line.len().saturating_add(1);
        if self.count > 0
            && (self.count >= self.batch_size
                || self.body.len().saturating_add(next_len) > self.batch_bytes)
        {
            self.flush();
        }

        self.body.extend_from_slice(line.as_bytes());
        self.body.push(b'\n');
        self.count += 1;

        if self.count >= self.batch_size || self.body.len() >= self.batch_bytes {
            self.flush();
        }
    }

    fn flush(&mut self) {
        if self.count == 0 {
            self.retry_failed_buffer(false);
            return;
        }

        let body = Bytes::from(std::mem::replace(
            &mut self.body,
            Vec::with_capacity(self.body_capacity),
        ));
        let count = std::mem::take(&mut self.count);
        let start = Instant::now();

        if !self.write_batch(body.clone(), count) {
            self.buffer_failed_batch(body, count);
        }
        self.last_flush = Instant::now();
        self.retry_failed_buffer(false);

        if self.status_enabled && self.last_report.elapsed() >= Duration::from_secs(60) {
            eprintln!(
                "log: direct Influx stats written={} spooled={} failed_buffer_records={} failed_buffer_bytes={} last_flush={:?}",
                self.written,
                self.spooled,
                self.failed_count,
                self.failed_bytes,
                start.elapsed()
            );
            self.last_report = Instant::now();
        }
    }

    fn finish(&mut self) {
        self.flush();
        while self.failed_count > 0 {
            self.retry_failed_buffer(true);
            if self.spool.is_none() || self.failed_count == 0 {
                break;
            }
            thread::sleep(Duration::from_secs(1));
        }
    }

    fn recv_timeout(&self) -> Duration {
        if self.count == 0 {
            return Duration::from_secs(1);
        }

        let remaining = self
            .flush_interval
            .saturating_sub(self.last_flush.elapsed());
        remaining.clamp(Duration::from_millis(1), Duration::from_secs(1))
    }

    fn should_flush_for_age(&self) -> bool {
        self.count > 0 && self.last_flush.elapsed() >= self.flush_interval
    }

    fn write_batch(&mut self, body: Bytes, count: usize) -> bool {
        match self.rt.block_on(self.client.write_line_protocol(
            &self.client.org,
            &self.bucket,
            body.clone(),
        )) {
            Ok(()) => {
                self.written = self.written.saturating_add(count);
                true
            }
            Err(_) => false,
        }
    }

    fn buffer_failed_batch(&mut self, body: Bytes, count: usize) {
        if body.is_empty() || count == 0 {
            return;
        }
        self.failed_bytes = self.failed_bytes.saturating_add(body.len());
        self.failed_count = self.failed_count.saturating_add(count);
        self.failed_batches.push(body);
    }

    fn retry_failed_buffer(&mut self, finishing: bool) {
        if self.failed_count == 0 {
            return;
        }

        let body = self.combined_failed_body();
        let count = self.failed_count;
        if self.write_batch(body, count) {
            self.failed_batches.clear();
            self.failed_count = 0;
            self.failed_bytes = 0;
            return;
        }

        if finishing || self.failed_buffer_is_full() {
            self.spool_failed_buffer();
        }
    }

    fn combined_failed_body(&self) -> Bytes {
        if self.failed_batches.len() == 1 {
            return self.failed_batches[0].clone();
        }

        let mut body = Vec::with_capacity(self.failed_bytes);
        for batch in &self.failed_batches {
            body.extend_from_slice(batch);
        }
        Bytes::from(body)
    }

    fn failed_buffer_is_full(&self) -> bool {
        self.failed_count >= self.batch_size || self.failed_bytes >= self.batch_bytes
    }

    fn spool_failed_buffer(&mut self) {
        let Some(spool) = &mut self.spool else {
            eprintln!(
                "log: no log-dir configured; keeping {} failed Influx records in memory",
                self.failed_count
            );
            return;
        };

        if let Err(e) =
            spool.write_batch(&self.failed_batches, self.failed_count, self.failed_bytes)
        {
            eprintln!("log: failed to append Influx recovery batch; retaining it for retry: {e}");
            return;
        }
        self.spooled = self.spooled.saturating_add(self.failed_count);
        self.failed_batches.clear();
        self.failed_count = 0;
        self.failed_bytes = 0;
    }
}

fn run_influx_log_worker(cfg: InfluxLogConfig, rx: Receiver<LogRecord>) {
    let mut writer = match DirectInfluxLogWriter::new(&cfg) {
        Ok(writer) => writer,
        Err(e) => {
            eprintln!("log: failed to initialize direct Influx writer; falling back to disk: {e}");
            if let Some(fallback) = cfg.recovery {
                run_file_log_worker(fallback, rx);
            } else {
                eprintln!("log: no log-dir configured; direct Influx fallback is unavailable");
            }
            return;
        }
    };

    if let Some(recovery) = cfg.recovery {
        LogManager::new(Some(recovery)).recover_uncompressed_logs();
    }
    loop {
        match rx.recv_timeout(writer.recv_timeout()) {
            Ok(record) => {
                writer.push_line(LineProtocolRecord::from(&record));
                if writer.should_flush_for_age() {
                    writer.flush();
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                if writer.count == 0 || writer.should_flush_for_age() {
                    writer.flush();
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if let Some(spool) = &mut writer.spool {
            spool.close_if_idle(FAILED_INFLUX_SPOOL_IDLE_CLOSE);
            spool.roll_if_due();
        }
    }
    writer.finish();
    if let Some(spool) = &mut writer.spool {
        spool.finish();
    }
}

struct FailedInfluxSpoolWriter {
    cfg: LogConfig,
    current: Option<BusLog>,
    current_records: usize,
    last_write_at: Option<Instant>,
}

impl FailedInfluxSpoolWriter {
    fn new(cfg: LogConfig) -> Self {
        Self {
            cfg,
            current: None,
            current_records: 0,
            last_write_at: None,
        }
    }

    fn write_batch(
        &mut self,
        batches: &[Bytes],
        count: usize,
        bytes: usize,
    ) -> std::io::Result<()> {
        self.ensure_log_ready()?;

        let start_size = self
            .current
            .as_ref()
            .map(|log| log.current_size)
            .unwrap_or(0);
        let write_result = {
            let log = self.current.as_mut().ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::Other,
                    "failed Influx spool log is not open",
                )
            })?;
            batches
                .iter()
                .try_for_each(|body| log.writer.write_all(body))
                .and_then(|()| log.writer.flush())
        };

        if let Err(e) = write_result {
            self.discard_failed_append(start_size);
            return Err(e);
        }

        if let Some(log) = self.current.as_mut() {
            log.current_size = log.current_size.saturating_add(bytes as u64);
        }
        self.current_records = self.current_records.saturating_add(count);
        self.last_write_at = Some(Instant::now());

        if self
            .current
            .as_ref()
            .is_some_and(|log| should_roll(log, &self.cfg))
        {
            if let Err(e) = self.roll_current("rollover") {
                eprintln!("log: failed to roll failed Influx spool: {e}");
            }
        }

        Ok(())
    }

    fn roll_if_due(&mut self) {
        if self
            .current
            .as_ref()
            .is_some_and(|log| should_roll(log, &self.cfg))
        {
            if let Err(e) = self.roll_current("rollover") {
                eprintln!("log: failed to roll failed Influx spool: {e}");
            }
        }
    }

    fn close_if_idle(&mut self, idle_after: Duration) {
        let Some(last_write_at) = self.last_write_at else {
            return;
        };
        if last_write_at.elapsed() < idle_after {
            return;
        }

        if let Err(e) = self.roll_current("idle") {
            eprintln!("log: failed to close idle failed Influx spool: {e}");
        }
    }

    fn finish(&mut self) {
        if let Err(e) = self.roll_current("shutdown") {
            eprintln!("log: failed to close failed Influx spool: {e}");
        }
    }

    fn ensure_log_ready(&mut self) -> std::io::Result<()> {
        if self
            .current
            .as_ref()
            .is_some_and(|log| should_roll(log, &self.cfg))
        {
            self.roll_current("rollover")?;
        }

        if self.current.is_none() {
            self.current = Some(open_failed_influx_spool_log(&self.cfg)?);
            self.current_records = 0;
        }

        Ok(())
    }

    fn roll_current(&mut self, reason: &str) -> std::io::Result<()> {
        let Some(log) = self.current.as_mut() else {
            return Ok(());
        };
        log.writer.flush()?;

        let Some(log) = self.current.take() else {
            return Ok(());
        };

        let path = log.path.clone();
        let size = log.current_size;
        let records = std::mem::take(&mut self.current_records);
        self.last_write_at = None;
        let (file, _) = log.writer.into_parts();

        if size == 0 {
            drop(file);
            let _ = remove_file(&path);
            return Ok(());
        }

        drop(file);
        if self.cfg.status_enabled {
            eprintln!(
                "log: closing failed Influx spool '{}' reason={} records={} bytes={}",
                path.display(),
                reason,
                records,
                size
            );
        }
        spawn_compression(path.clone(), self.cfg.clone());
        Ok(())
    }

    fn discard_failed_append(&mut self, start_size: u64) {
        let Some(log) = self.current.take() else {
            return;
        };

        let path = log.path.clone();
        let (file, _) = log.writer.into_parts();
        if let Err(e) = file.set_len(start_size) {
            eprintln!(
                "log: failed to truncate partial failed Influx spool '{}': {e}",
                path.display()
            );
        }
        drop(file);
        self.last_write_at = None;

        if start_size == 0 {
            let _ = remove_file(&path);
        } else {
            spawn_compression(path, self.cfg.clone());
        }
        self.current_records = 0;
    }
}

fn open_failed_influx_spool_log(cfg: &LogConfig) -> std::io::Result<BusLog> {
    create_dir_all(&cfg.tmp)?;
    let stamp = Local::now().format("%Y-%m-%d_%H%M%S");
    let nanos = now_unix_nanos();
    let path = cfg
        .tmp
        .join(format!("{}-failed-{stamp}-{nanos}.lp", cfg.label));
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    Ok(BusLog {
        opened_at: Instant::now(),
        current_size: 0,
        writer: BufWriter::new(file),
        path,
    })
}

fn log_file_path(base: &Path, bus: &str) -> PathBuf {
    let stamp = Local::now().format("%Y-%m-%d_%H%M%S");
    base.join(format!("{bus}-{stamp}.lp"))
}

fn open_bus_log(base: &Path, bus: &str, status_enabled: bool) -> std::io::Result<BusLog> {
    create_dir_all(base)?;
    let path = log_file_path(base, bus);
    let file = OpenOptions::new().create(true).append(true).open(&path)?;
    if status_enabled {
        eprintln!("log: opening file {:?}", path);
    }
    let size = file.metadata().ok().map(|m| m.len()).unwrap_or(0);
    Ok(BusLog {
        opened_at: Instant::now(),
        current_size: size,
        writer: BufWriter::new(file),
        path,
    })
}

fn should_roll(log: &BusLog, cfg: &LogConfig) -> bool {
    log.current_size >= cfg.max_bytes || log.opened_at.elapsed() >= cfg.max_age
}

fn print_roll_reason(log: &BusLog, cfg: &LogConfig) {
    let elapsed = log.opened_at.elapsed();
    let secs = elapsed.as_secs_f64();
    let size_mb = log.current_size / (1024 * 1024);
    let time_triggered = elapsed >= cfg.max_age;
    let size_triggered = log.current_size >= cfg.max_bytes;
    let reason = match (time_triggered, size_triggered) {
        (true, true) => "time and size",
        (true, false) => "time",
        (false, true) => "size",
        (false, false) => "policy",
    };
    eprintln!(
        "log: opening new log (reason: {reason}, duration: {:.1}s, size: {} MB)",
        secs, size_mb
    );
}

fn spawn_compression(path: PathBuf, cfg: LogConfig) {
    if let Err(e) = thread::Builder::new()
        .name("log-compress".into())
        .spawn(move || {
            // The logger may inherit SCHED_FIFO from systemd. Change only this thread.
            let priority = libc::sched_param { sched_priority: 0 };
            if unsafe { libc::sched_setscheduler(0, libc::SCHED_OTHER, &priority) } == -1 {
                eprintln!(
                    "log: cannot switch compression to normal scheduling for '{}': {}",
                    path.display(),
                    std::io::Error::last_os_error()
                );
                return;
            }
            let start_time = Instant::now();
            match compress_and_remove(&path, &cfg.dir) {
                Ok(gz) => {
                    let size_mb = metadata(&gz).map(|m| m.len() / (1024 * 1024)).unwrap_or(0);
                    if cfg.status_enabled {
                        eprintln!(
                            "log: compressed '{}' -> '{}', size: {}MB duration: {:?}",
                            path.display(),
                            gz.display(),
                            size_mb,
                            start_time.elapsed(),
                        );
                    }
                }
                Err(e) => eprintln!("log: compression failed for '{}': {e}", path.display()),
            }
        })
    {
        eprintln!("log: failed to spawn compression thread: {e}");
    }
}

fn compress_and_remove(orig_path: &Path, dest_folder: &Path) -> std::io::Result<PathBuf> {
    let mut gz_path = orig_path.to_path_buf();
    let archive_extension = match orig_path.extension().and_then(|ext| ext.to_str()) {
        Some("lp") => "lp.tar.gz",
        _ => "log.tar.gz",
    };
    gz_path.set_extension(archive_extension);

    let tar_gz = File::create(&gz_path)?;
    let enc = GzEncoder::new(tar_gz, Compression::default());
    let mut tar = Builder::new(enc);
    tar.append_path_with_name(orig_path, orig_path.file_name().unwrap())?;
    let enc = tar.into_inner()?;
    enc.finish()?;

    let final_path = dest_folder.join(gz_path.file_name().unwrap());
    create_dir_all(dest_folder)?;
    rename(&gz_path, &final_path)?;
    remove_file(orig_path)?;
    Ok(final_path)
}

fn find_uncompressed_logs(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut ret = Vec::new();
    if !dir.exists() {
        return Ok(ret);
    }
    for entry in read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|ext| ext == "log" || ext == "lp")
        {
            ret.push(path);
        }
    }
    Ok(ret)
}

#[allow(dead_code)]
fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn now_unix_nanos() -> u128 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}
