use crate::core::api::{auth_message, brief_body, StashApi};
use crate::core::browser::DownloadItem;
use crate::core::error::{StashError, StashResult};
use crate::core::util::{long_path, norm_key, safe_name};
use futures::StreamExt;
use md5::{Digest, Md5};
use reqwest::header::{CONTENT_LENGTH, CONTENT_RANGE};
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;
use tokio::sync::{Mutex as AsyncMutex, Semaphore};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DownloadStats {
    pub files_total: usize,
    pub files_done: usize,
    pub files_skipped: usize,
    pub files_failed: usize,
    pub bytes_total: u64,
    pub bytes_done: u64,
    pub speed_bps: f64,
    pub eta_seconds: Option<f64>,
    pub current: Vec<String>,
    pub elapsed: f64,
}

impl DownloadStats {
    pub fn percent(&self) -> f64 {
        if self.bytes_total == 0 {
            if self.files_total == 0 {
                0.0
            } else {
                (100.0 * (self.files_done + self.files_skipped) as f64 / self.files_total as f64)
                    .min(100.0)
            }
        } else {
            (100.0 * self.bytes_done as f64 / self.bytes_total as f64).min(100.0)
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DownloadResult {
    pub files_total: usize,
    pub files_done: usize,
    pub files_skipped: usize,
    pub files_failed: usize,
    pub bytes_total: u64,
    pub bytes_done: u64,
    pub cancelled: bool,
    pub errors: Vec<(String, String)>,
    pub failed_items: Vec<DownloadItem>,
    pub warnings: Vec<String>,
    pub zip_path: Option<String>,
    pub elapsed: f64,
}

impl DownloadResult {
    pub fn ok(&self) -> bool {
        self.errors.is_empty() && !self.cancelled
    }
}

#[derive(Debug, Clone)]
pub enum DownloadEvent {
    Progress(DownloadStats),
    FileDone {
        rel_display: String,
        bytes: u64,
        skipped: bool,
    },
    FileError {
        rel_display: String,
        error: String,
    },
    Done(DownloadResult),
}

#[derive(Clone, Default)]
pub struct DownloaderOptions {
    pub workers: usize,
    pub verify_md5: bool,
    pub resume: bool,
    pub overwrite: bool,
    pub chart_dirs: Vec<String>,
    pub bandwidth_limit_kbps: u64,
    pub make_zip: bool,
    pub zip_label: String,
}

struct BandwidthLimiter {
    bytes_per_sec: f64,
    next_allowed: AsyncMutex<Instant>,
}

impl BandwidthLimiter {
    fn new(kbps: u64) -> Option<Arc<Self>> {
        if kbps == 0 {
            None
        } else {
            Some(Arc::new(Self {
                bytes_per_sec: (kbps as f64) * 1024.0,
                next_allowed: AsyncMutex::new(Instant::now()),
            }))
        }
    }

    async fn acquire(&self, bytes: u64, cancel: &CancellationToken) -> StashResult<()> {
        if bytes == 0 || self.bytes_per_sec <= 0.0 {
            return Ok(());
        }
        let chunk_dur = Duration::from_secs_f64(bytes as f64 / self.bytes_per_sec);
        let sleep_until = {
            let mut next = self.next_allowed.lock().await;
            let now = Instant::now();
            if *next < now {
                *next = now;
            }
            *next += chunk_dur;
            *next
        };
        let now = Instant::now();
        if sleep_until > now {
            let wait = sleep_until - now;
            tokio::select! {
                biased;
                _ = cancel.cancelled() => return Err(StashError::Cancelled),
                _ = tokio::time::sleep(wait) => {}
            }
        }
        Ok(())
    }
}

struct SharedState {
    started: Instant,
    files_total: usize,
    bytes_total: u64,
    files_done: AtomicUsize,
    files_skipped: AtomicUsize,
    files_failed: AtomicUsize,
    bytes_done: AtomicU64,
    auth_failed: AtomicBool,
    active: Mutex<HashMap<usize, String>>,
    errors: Mutex<Vec<(String, String)>>,
    failed_items: Mutex<Vec<DownloadItem>>,
    speed_samples: Mutex<VecDeque<(Instant, u64)>>,
    last_emit: Mutex<Instant>,
}

impl SharedState {
    fn snapshot(&self) -> DownloadStats {
        let now = Instant::now();
        let done = self.bytes_done.load(Ordering::Relaxed);
        let speed = {
            let mut samples = self.speed_samples.lock().unwrap();
            samples.push_back((now, done));
            while samples.len() > 2 {
                if let Some(&(t0, _)) = samples.front() {
                    if now.duration_since(t0) > Duration::from_secs(6) {
                        samples.pop_front();
                        continue;
                    }
                }
                break;
            }
            if samples.len() >= 2 {
                let (t0, b0) = *samples.front().unwrap();
                let dt = now.duration_since(t0).as_secs_f64();
                if dt > 0.2 {
                    (done.saturating_sub(b0)) as f64 / dt
                } else {
                    0.0
                }
            } else {
                0.0
            }
        };

        let mut current: Vec<String> = self
            .active
            .lock()
            .map(|m| m.values().cloned().collect())
            .unwrap_or_default();
        current.sort();

        let eta_seconds = if speed > 1024.0 && self.bytes_total > done {
            Some((self.bytes_total - done) as f64 / speed)
        } else {
            None
        };

        DownloadStats {
            files_total: self.files_total,
            files_done: self.files_done.load(Ordering::Relaxed),
            files_skipped: self.files_skipped.load(Ordering::Relaxed),
            files_failed: self.files_failed.load(Ordering::Relaxed),
            bytes_total: self.bytes_total,
            bytes_done: done,
            speed_bps: speed,
            eta_seconds,
            current,
            elapsed: now.duration_since(self.started).as_secs_f64(),
        }
    }

    fn maybe_emit<F: Fn(DownloadEvent)>(&self, force: bool, on_event: &F) {
        let now = Instant::now();
        if !force {
            if let Ok(mut last) = self.last_emit.lock() {
                if now.duration_since(*last) < Duration::from_millis(160) {
                    return;
                }
                *last = now;
            }
        } else if let Ok(mut last) = self.last_emit.lock() {
            *last = now;
        }
        on_event(DownloadEvent::Progress(self.snapshot()));
    }
}

pub async fn run_download<F>(
    api: StashApi,
    dest_root: PathBuf,
    items: Vec<DownloadItem>,
    opts: DownloaderOptions,
    cancel: CancellationToken,
    on_event: F,
) -> DownloadResult
where
    F: Fn(DownloadEvent) + Send + Sync + 'static,
{
    let items: Vec<DownloadItem> = items
        .into_iter()
        .filter(|i| !i.rel_path.as_os_str().is_empty())
        .collect();

    let started = Instant::now();
    let files_total = items.len();
    let bytes_total: u64 = items.iter().map(|i| i.size).sum();

    if items.is_empty() {
        let res = DownloadResult {
            files_total: 0,
            bytes_total: 0,
            ..Default::default()
        };
        on_event(DownloadEvent::Done(res.clone()));
        return res;
    }

    let _ = tokio::fs::create_dir_all(long_path(&dest_root)).await;

    let mut unique_dirs = std::collections::HashSet::new();
    for item in &items {
        if let Some(parent) = item.rel_path.parent() {
            if !parent.as_os_str().is_empty() {
                unique_dirs.insert(dest_root.join(parent));
            }
        }
    }
    for dir in unique_dirs {
        let _ = tokio::fs::create_dir_all(long_path(&dir)).await;
    }

    let state = Arc::new(SharedState {
        started,
        files_total,
        bytes_total,
        files_done: AtomicUsize::new(0),
        files_skipped: AtomicUsize::new(0),
        files_failed: AtomicUsize::new(0),
        bytes_done: AtomicU64::new(0),
        auth_failed: AtomicBool::new(false),
        active: Mutex::new(HashMap::new()),
        errors: Mutex::new(Vec::new()),
        failed_items: Mutex::new(Vec::new()),
        speed_samples: Mutex::new(VecDeque::new()),
        last_emit: Mutex::new(started),
    });

    let on_event = Arc::new(on_event);
    state.maybe_emit(true, on_event.as_ref());

    let limiter = BandwidthLimiter::new(opts.bandwidth_limit_kbps);
    let workers = opts.workers.clamp(1, 32).min(files_total.max(1));
    let sem = Arc::new(Semaphore::new(workers));
    let items_for_zip = items.clone();
    let mut handles = Vec::with_capacity(files_total);

    for (idx, item) in items.into_iter().enumerate() {
        let sem = sem.clone();
        let api = api.clone();
        let dest_root = dest_root.clone();
        let opts = opts.clone();
        let state = state.clone();
        let cancel = cancel.clone();
        let on_event = on_event.clone();
        let limiter = limiter.clone();

        handles.push(tokio::spawn(async move {
            let Ok(_permit) = sem.acquire().await else {
                return;
            };
            if cancel.is_cancelled() || state.auth_failed.load(Ordering::Relaxed) {
                return;
            }
            if let Ok(mut act) = state.active.lock() {
                act.insert(idx, item.file_name());
            }
            let res = download_one(
                &api,
                &dest_root,
                &item,
                &opts,
                &state,
                &cancel,
                limiter.as_deref(),
                on_event.as_ref(),
            )
            .await;

            if let Ok(mut act) = state.active.lock() {
                act.remove(&idx);
            }

            match res {
                Ok((bytes, skipped)) => {
                    if skipped {
                        state.files_skipped.fetch_add(1, Ordering::Relaxed);
                        state
                            .bytes_done
                            .fetch_add(item.size.max(bytes), Ordering::Relaxed);
                    } else {
                        state.files_done.fetch_add(1, Ordering::Relaxed);
                    }
                    on_event(DownloadEvent::FileDone {
                        rel_display: item.rel_display.clone(),
                        bytes,
                        skipped,
                    });
                    state.maybe_emit(true, on_event.as_ref());
                }
                Err(StashError::Cancelled) => {}
                Err(StashError::Auth(msg)) => {
                    state.auth_failed.store(true, Ordering::Relaxed);
                    record_error(&state, &item, msg, on_event.as_ref());
                    cancel.cancel();
                }
                Err(err) => {
                    record_error(&state, &item, err.to_string(), on_event.as_ref());
                }
            }
        }));
    }

    for h in handles {
        let _ = h.await;
    }

    state.maybe_emit(true, on_event.as_ref());

    let bytes_done = state.bytes_done.load(Ordering::Relaxed);
    let mut warnings = if bytes_done > 0 && !cancel.is_cancelled() {
        let root_clone = dest_root.clone();
        let cdirs = opts.chart_dirs.clone();
        tokio::task::spawn_blocking(move || audit_chart_folders(&root_clone, &cdirs))
            .await
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let errs_vec = state
        .errors
        .lock()
        .map(|e| e.clone())
        .unwrap_or_default();
    let failed_items_vec = state
        .failed_items
        .lock()
        .map(|e| e.clone())
        .unwrap_or_default();
    let was_cancelled = cancel.is_cancelled() && !state.auth_failed.load(Ordering::Relaxed);

    let mut zip_path: Option<String> = None;
    if opts.make_zip && !was_cancelled && errs_vec.is_empty() && !items_for_zip.is_empty() {
        let dest_zip = dest_root.clone();
        let label = if opts.zip_label.trim().is_empty() {
            "DJMAX-Stash-Archive".to_string()
        } else {
            opts.zip_label.clone()
        };
        match tokio::task::spawn_blocking(move || create_plan_zip(&dest_zip, &label, &items_for_zip))
            .await
        {
            Ok(Ok(Some(zp))) => {
                zip_path = Some(zp.to_string_lossy().into_owned());
            }
            Ok(Ok(None)) => {}
            Ok(Err(e)) => {
                warnings.push(format!("ZIP export failed: {e}"));
            }
            Err(e) => {
                warnings.push(format!("ZIP export task failed: {e}"));
            }
        }
    }

    let result = DownloadResult {
        files_total,
        files_done: state.files_done.load(Ordering::Relaxed),
        files_skipped: state.files_skipped.load(Ordering::Relaxed),
        files_failed: state.files_failed.load(Ordering::Relaxed),
        bytes_total,
        bytes_done,
        cancelled: was_cancelled,
        errors: errs_vec,
        failed_items: failed_items_vec,
        warnings,
        zip_path,
        elapsed: started.elapsed().as_secs_f64(),
    };
    on_event(DownloadEvent::Done(result.clone()));
    result
}

fn record_error<F: Fn(DownloadEvent)>(
    state: &SharedState,
    item: &DownloadItem,
    msg: String,
    on_event: &F,
) {
    state.files_failed.fetch_add(1, Ordering::Relaxed);
    if let Ok(mut errs) = state.errors.lock() {
        errs.push((item.key.clone(), msg.clone()));
    }
    if let Ok(mut failed) = state.failed_items.lock() {
        failed.push(item.clone());
    }
    on_event(DownloadEvent::FileError {
        rel_display: item.rel_display.clone(),
        error: msg,
    });
    state.maybe_emit(true, on_event);
}

#[allow(clippy::too_many_arguments)]
async fn download_one<F: Fn(DownloadEvent)>(
    api: &StashApi,
    dest_root: &Path,
    item: &DownloadItem,
    opts: &DownloaderOptions,
    state: &SharedState,
    cancel: &CancellationToken,
    limiter: Option<&BandwidthLimiter>,
    on_event: &F,
) -> StashResult<(u64, bool)> {
    if cancel.is_cancelled() {
        return Err(StashError::Cancelled);
    }

    let dest = dest_root.join(&item.rel_path);
    let part = dest.with_file_name(format!(
        "{}.part",
        dest.file_name().unwrap_or_default().to_string_lossy()
    ));

    let dest_lp = long_path(&dest);
    let part_lp = long_path(&part);

    if !opts.overwrite {
        if let Ok(meta) = tokio::fs::metadata(&dest_lp).await {
            if meta.is_file() {
                let existing = meta.len();
                if (item.size > 0 && existing == item.size) || item.size == 0 {
                    return Ok((if item.size > 0 { item.size } else { existing }, true));
                }
            }
        }
    }

    let mut offset = 0u64;
    if opts.resume && !opts.overwrite {
        if let Ok(meta) = tokio::fs::metadata(&part_lp).await {
            if meta.is_file() {
                offset = meta.len();
                if item.size > 0 && offset >= item.size {
                    offset = 0;
                    let _ = tokio::fs::remove_file(&part_lp).await;
                }
            }
        }
    }

    if offset > 0 {
        state.bytes_done.fetch_add(offset, Ordering::Relaxed);
    }

    // Stream-hash any existing `.part` prefix in 256 KB chunks so large .mp4s don't spike RAM.
    let mut hasher = if opts.verify_md5 {
        if offset > 0 {
            let part_clone = part_lp.clone();
            match tokio::task::spawn_blocking(move || hash_file_prefix(&part_clone)).await {
                Ok(Ok(h)) => Some(h),
                _ => {
                    state.bytes_done.fetch_sub(offset, Ordering::Relaxed);
                    offset = 0;
                    let _ = tokio::fs::remove_file(&part_lp).await;
                    Some(Md5::new())
                }
            }
        } else {
            Some(Md5::new())
        }
    } else {
        None
    };

    let mut written = offset;
    let mut remote_size = item.size;
    let max_stream_retries = api.config.retries.max(3);
    let mut attempt = 0usize;

    let mut ranged_done = false;
    if written == 0
        && item.size >= 4 * 1024 * 1024
        && opts.bandwidth_limit_kbps == 0
        && opts.workers >= 4
    {
        if try_ranged_download(
            api,
            &dest,
            &part_lp,
            &item.key,
            item.size,
            state,
            cancel,
            on_event,
        )
        .await?
        {
            written = item.size;
            ranged_done = true;
            if opts.verify_md5 {
                let part_clone = part_lp.clone();
                hasher = Some(
                    tokio::task::spawn_blocking(move || hash_file_prefix(&part_clone))
                        .await
                        .map_err(|e| StashError::Other(e.to_string()))??,
                );
            }
        }
    }

    if !ranged_done {
    loop {
        let mut resp = api.open_object(&item.key, written).await?;
        let mut status = resp.status();

        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(StashError::Auth(auth_message(status, b"")));
        }
        if status == StatusCode::NOT_FOUND {
            return Err(StashError::NotFound(format!(
                "{} vanished from the bucket",
                item.key
            )));
        }
        if status == StatusCode::RANGE_NOT_SATISFIABLE && written > 0 {
            state.bytes_done.fetch_sub(written, Ordering::Relaxed);
            written = 0;
            let _ = tokio::fs::remove_file(&part_lp).await;
            if let Some(ref mut h) = hasher {
                *h = Md5::new();
            }
            resp = api.open_object(&item.key, 0).await?;
            status = resp.status();
        }
        if written > 0 && status != StatusCode::PARTIAL_CONTENT {
            state.bytes_done.fetch_sub(written, Ordering::Relaxed);
            written = 0;
            let _ = tokio::fs::remove_file(&part_lp).await;
            if let Some(ref mut h) = hasher {
                *h = Md5::new();
            }
        }
        if status != StatusCode::OK && status != StatusCode::PARTIAL_CONTENT {
            let body = resp.bytes().await.unwrap_or_default();
            return Err(StashError::Other(format!(
                "HTTP {}: {}",
                status.as_u16(),
                brief_body(&body)
            )));
        }

        let header_total = extract_total_size(resp.headers(), item.size);
        if header_total > 0 {
            remote_size = header_total;
        }

        let mut file = if written > 0 {
            tokio::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&part_lp)
                .await?
        } else {
            match tokio::fs::File::create(&part_lp).await {
                Ok(f) => f,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    if let Some(parent) = dest.parent() {
                        tokio::fs::create_dir_all(long_path(parent)).await?;
                    }
                    tokio::fs::File::create(&part_lp).await?
                }
                Err(err) => return Err(err.into()),
            }
        };

        let mut stream = resp.bytes_stream();
        let mut stream_err: Option<String> = None;

        loop {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => {
                    let _ = file.flush().await;
                    return Err(StashError::Cancelled);
                }
                next = stream.next() => {
                    match next {
                        Some(Ok(chunk)) => {
                            let len = chunk.len() as u64;
                            if let Some(lim) = limiter {
                                if let Err(err) = lim.acquire(len, cancel).await {
                                    let _ = file.flush().await;
                                    return Err(err);
                                }
                            }
                            file.write_all(&chunk).await?;
                            if let Some(ref mut h) = hasher {
                                h.update(&chunk);
                            }
                            state.bytes_done.fetch_add(len, Ordering::Relaxed);
                            state.maybe_emit(false, on_event);
                        }
                        Some(Err(err)) => {
                            let _ = file.flush().await;
                            stream_err = Some(format!("Stream interrupted: {err}"));
                            break;
                        }
                        None => break,
                    }
                }
            }
        }

        file.flush().await?;
        drop(file);

        let fh_size = tokio::fs::metadata(&part_lp).await?.len();
        written = fh_size;

        let incomplete = remote_size > 0 && fh_size < remote_size;
        if let Some(err_msg) = stream_err {
            if attempt < max_stream_retries && (opts.resume || fh_size == 0) {
                attempt += 1;
                let delay = Duration::from_secs_f64((0.5 * 2f64.powi((attempt - 1) as i32)).min(8.0));
                tokio::select! {
                    biased;
                    _ = cancel.cancelled() => return Err(StashError::Cancelled),
                    _ = tokio::time::sleep(delay) => {}
                }
                continue;
            }
            return Err(StashError::Network(err_msg));
        }

        if incomplete {
            if attempt < max_stream_retries && opts.resume {
                attempt += 1;
                let delay = Duration::from_secs_f64((0.5 * 2f64.powi((attempt - 1) as i32)).min(8.0));
                tokio::select! {
                    biased;
                    _ = cancel.cancelled() => return Err(StashError::Cancelled),
                    _ = tokio::time::sleep(delay) => {}
                }
                continue;
            }
            let _ = tokio::fs::remove_file(&part_lp).await;
            return Err(StashError::Network(format!(
                "Incomplete download ({fh_size} of {remote_size} bytes)"
            )));
        }

        if remote_size > 0 && fh_size != remote_size {
            let _ = tokio::fs::remove_file(&part_lp).await;
            return Err(StashError::Network(format!(
                "Incomplete download ({fh_size} of {remote_size} bytes)"
            )));
        }

        break;
    }
    }

    let fh_size = tokio::fs::metadata(&part_lp).await?.len();

    if let Some(h) = hasher {
        let clean_etag = item.etag.trim_matches('"');
        if !clean_etag.is_empty() && !clean_etag.contains('-') {
            let digest = format!("{:x}", h.finalize());
            if !digest.eq_ignore_ascii_case(clean_etag) {
                let _ = tokio::fs::remove_file(&part_lp).await;
                return Err(StashError::Network(
                    "Checksum mismatch (file corrupted in transit)".to_string(),
                ));
            }
        }
    }

    if tokio::fs::metadata(&dest_lp).await.is_ok() {
        let _ = tokio::fs::remove_file(&dest_lp).await;
    }
    tokio::fs::rename(&part_lp, &dest_lp).await?;
    Ok((written.max(fh_size), false))
}

#[allow(clippy::too_many_arguments)]
async fn try_ranged_download<F: Fn(DownloadEvent)>(
    api: &StashApi,
    dest: &Path,
    part_lp: &Path,
    key: &str,
    total_size: u64,
    state: &SharedState,
    cancel: &CancellationToken,
    on_event: &F,
) -> StashResult<bool> {
    use std::io::{Seek, SeekFrom, Write};

    let std_file = match std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(part_lp)
    {
        Ok(f) => f,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            if let Some(parent) = dest.parent() {
                let _ = tokio::fs::create_dir_all(long_path(parent)).await;
            }
            std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(part_lp)?
        }
        Err(err) => return Err(err.into()),
    };
    std_file.set_len(total_size)?;
    let file_arc = Arc::new(std::sync::Mutex::new(std_file));

    let chunks = 4u64;
    let chunk_size = total_size.div_ceil(chunks);
    let added_bytes = Arc::new(AtomicU64::new(0));

    let mut futs = Vec::with_capacity(chunks as usize);
    for i in 0..chunks {
        let start = i * chunk_size;
        if start >= total_size {
            break;
        }
        let end = ((i + 1) * chunk_size - 1).min(total_size - 1);
        let file_arc = file_arc.clone();
        let added_bytes = added_bytes.clone();

        futs.push(async move {
            let resp = api.open_object_range(key, start, Some(end)).await?;
            let status = resp.status();
            if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
                return Err(StashError::Auth(auth_message(status, b"")));
            }
            if status == StatusCode::NOT_FOUND {
                return Err(StashError::NotFound(format!("{key} vanished from the bucket")));
            }
            if status != StatusCode::PARTIAL_CONTENT {
                return Err(StashError::Other(format!(
                    "Range request returned HTTP {}",
                    status.as_u16()
                )));
            }

            let mut pos = start;
            let mut stream = resp.bytes_stream();
            loop {
                tokio::select! {
                    biased;
                    _ = cancel.cancelled() => return Err(StashError::Cancelled),
                    next = stream.next() => {
                        match next {
                            Some(Ok(chunk)) => {
                                let len = chunk.len() as u64;
                                if pos + len > end + 1 {
                                    return Err(StashError::Other("Range chunk overflow".to_string()));
                                }
                                {
                                    let mut guard = file_arc
                                        .lock()
                                        .map_err(|_| StashError::Other("File lock poisoned".to_string()))?;
                                    guard.seek(SeekFrom::Start(pos))?;
                                    guard.write_all(&chunk)?;
                                }
                                pos += len;
                                added_bytes.fetch_add(len, Ordering::Relaxed);
                                state.bytes_done.fetch_add(len, Ordering::Relaxed);
                                state.maybe_emit(false, on_event);
                            }
                            Some(Err(err)) => {
                                return Err(StashError::Network(format!("Stream interrupted: {err}")));
                            }
                            None => break,
                        }
                    }
                }
            }
            if pos != end + 1 {
                return Err(StashError::Network(format!(
                    "Incomplete range chunk ({} of {} bytes)",
                    pos - start,
                    end - start + 1
                )));
            }
            Ok::<(), StashError>(())
        });
    }

    let res = futures::future::try_join_all(futs).await;
    drop(file_arc);

    match res {
        Ok(_) => Ok(true),
        Err(err) => {
            let added = added_bytes.load(Ordering::Relaxed);
            if added > 0 {
                state.bytes_done.fetch_sub(added, Ordering::Relaxed);
            }
            let _ = tokio::fs::remove_file(part_lp).await;
            match err {
                StashError::Cancelled | StashError::Auth(_) | StashError::NotFound(_) => Err(err),
                _ => Ok(false),
            }
        }
    }
}

fn hash_file_prefix(path: &Path) -> std::io::Result<Md5> {
    let mut f = std::fs::File::open(path)?;
    let mut hasher = Md5::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher)
}

fn extract_total_size(headers: &reqwest::header::HeaderMap, fallback: u64) -> u64 {
    if let Some(cr) = headers.get(CONTENT_RANGE).and_then(|v| v.to_str().ok()) {
        if let Some((_, tail)) = cr.rsplit_once('/') {
            if let Ok(total) = tail.trim().parse::<u64>() {
                return total;
            }
        }
    }
    if let Some(cl) = headers.get(CONTENT_LENGTH).and_then(|v| v.to_str().ok()) {
        if let Ok(len) = cl.trim().parse::<u64>() {
            return len;
        }
    }
    fallback
}

fn audit_chart_folders(root: &Path, chart_dirs: &[String]) -> Vec<String> {
    let norms: std::collections::HashSet<String> =
        chart_dirs.iter().map(|c| norm_key(c)).collect();
    let mut warnings = Vec::new();
    let mut stack = vec![root.to_path_buf()];

    while let Some(dir) = stack.pop() {
        if warnings.len() >= 6 {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut subdirs = Vec::new();
        let mut files = Vec::new();
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                subdirs.push(p);
            } else if p.is_file() {
                if let Some(n) = p.file_name().map(|s| s.to_string_lossy().to_lowercase()) {
                    files.push(n);
                }
            }
        }
        if let Some(folder_name) = dir.file_name().and_then(|n| n.to_str()) {
            if norms.contains(&norm_key(folder_name)) {
                let rel = dir
                    .strip_prefix(root)
                    .unwrap_or(&dir)
                    .to_string_lossy()
                    .replace('\\', "/");
                if !files
                    .iter()
                    .any(|n| n.ends_with(".ogg") || n.ends_with(".mp3") || n.ends_with(".wav"))
                {
                    warnings.push(format!("check: {rel} - no keysound (.ogg) found"));
                }
                if !files.iter().any(|n| n.ends_with(".pt")) {
                    warnings.push(format!("check: {rel} - no .pt charts found"));
                }
            }
        }
        stack.extend(subdirs);
    }
    warnings
}

fn create_plan_zip(
    dest_root: &Path,
    label: &str,
    items: &[DownloadItem],
) -> StashResult<Option<PathBuf>> {
    let mut existing = Vec::new();
    for item in items {
        let lp = long_path(&dest_root.join(&item.rel_path));
        if lp.is_file() {
            existing.push((item.rel_display.clone(), lp));
        }
    }
    if existing.is_empty() {
        return Ok(None);
    }

    let zip_name = format!("{}.zip", safe_name(label, "DJMAX-Stash-Archive"));
    let zip_path = dest_root.join(zip_name);
    let zip_lp = long_path(&zip_path);
    let tmp_lp = zip_lp.with_extension("zip.tmp");

    {
        let file = std::fs::File::create(&tmp_lp)?;
        let mut writer = zip::ZipWriter::new(file);
        let mut seen_entries = HashSet::new();
        let mut buf = vec![0u8; 256 * 1024];

        for (rel_display, src_lp) in existing {
            let entry_name = dedup_zip_name(&rel_display, &mut seen_entries);
            let lower = entry_name.to_ascii_lowercase();
            let is_media = lower.ends_with(".ogg")
                || lower.ends_with(".mp4")
                || lower.ends_with(".mp3")
                || lower.ends_with(".webm")
                || lower.ends_with(".bik")
                || lower.ends_with(".png")
                || lower.ends_with(".jpg")
                || lower.ends_with(".jpeg")
                || lower.ends_with(".zip");

            let options = zip::write::SimpleFileOptions::default().compression_method(
                if is_media {
                    zip::CompressionMethod::Stored
                } else {
                    zip::CompressionMethod::Deflated
                },
            );
            writer
                .start_file(&entry_name, options)
                .map_err(|e| StashError::Other(format!("ZIP start_file failed: {e}")))?;

            let mut src = std::fs::File::open(&src_lp)?;
            loop {
                let n = src.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                writer.write_all(&buf[..n])?;
            }
        }
        writer
            .finish()
            .map_err(|e| StashError::Other(format!("ZIP finish failed: {e}")))?;
    }

    if zip_lp.exists() {
        let _ = std::fs::remove_file(&zip_lp);
    }
    std::fs::rename(&tmp_lp, &zip_lp)?;
    Ok(Some(zip_path))
}

fn dedup_zip_name(candidate: &str, seen: &mut HashSet<String>) -> String {
    let clean = candidate.replace('\\', "/");
    if seen.insert(clean.to_ascii_lowercase()) {
        return clean;
    }
    let (stem, ext) = match clean.rsplit_once('.') {
        Some((s, e)) => (s.to_string(), format!(".{e}")),
        None => (clean.clone(), String::new()),
    };
    for i in 2..=9999 {
        let next = format!("{stem}_{i}{ext}");
        if seen.insert(next.to_ascii_lowercase()) {
            return next;
        }
    }
    clean
}
