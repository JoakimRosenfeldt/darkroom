pub mod ai_inference;
pub mod catalog;
pub mod commands;
pub mod compute;
pub mod develop;
pub mod export_runner;
pub mod gpu;
pub mod image_pipeline;
pub mod library_query;
pub mod native;
pub mod v3;

use serde_json::{Value, json};
use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashMap, VecDeque},
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Instant,
};

#[derive(Clone, Debug)]
pub struct BackendEvent {
    pub channel: String,
    pub payload: Value,
}

pub struct Backend {
    pub native_catalog_work: Arc<tokio::sync::Mutex<()>>,
    pub catalog: Mutex<catalog::CatalogService>,
    backup_timer: Mutex<Option<BackupTimer>>,
    pub develop: Mutex<develop::DevelopService>,
    pub batch: Mutex<develop::batch::BatchService>,
    pub native: native::NativeContext,
    events: tokio::sync::broadcast::Sender<BackendEvent>,
    raw_decode_jobs: Arc<RawDecodeJobs>,
}

struct BackupTimer {
    stop: std::sync::mpsc::Sender<()>,
    handle: std::thread::JoinHandle<()>,
}

impl BackupTimer {
    fn stop(self) {
        let _ = self.stop.send(());
        let _ = self.handle.join();
    }
}

pub fn user_data_path() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("DARKROOM_USER_DATA") {
        return Ok(PathBuf::from(path));
    }
    let base = directories::BaseDirs::new().ok_or("The user data directory is unavailable.")?;
    // Keep the existing Darkroom app-data location so existing catalogs and settings remain available.
    Ok(base.config_dir().join("darkroom"))
}

pub fn app_cache_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("DARKROOM_USER_DATA") {
        return Some(PathBuf::from(path).join("cache"));
    }
    directories::ProjectDirs::from("com", "darkroom", "darkroom")
        .map(|dirs| dirs.cache_dir().to_path_buf())
        .or_else(|| directories::BaseDirs::new().map(|b| b.cache_dir().join("darkroom")))
}

pub fn resource_dir_path() -> PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        #[cfg(target_os = "macos")]
        {
            let mac_res = dir.join("../Resources");
            if mac_res.is_dir() {
                return mac_res;
            }
        }
        return dir.to_path_buf();
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn sync_backup_timer(backend: &Arc<Backend>) -> Result<(), String> {
    let active = backend
        .catalog
        .lock()
        .map_err(|_| "Catalog service is unavailable.")?
        .active_path()
        .is_some();
    let mut timer = backend
        .backup_timer
        .lock()
        .map_err(|_| "Backup timer is unavailable.")?;
    if !active {
        if let Some(timer) = timer.take() {
            timer.stop();
        }
    } else if timer.is_none() {
        let (stop, receiver) = std::sync::mpsc::channel();
        let weak = Arc::downgrade(backend);
        let handle = std::thread::spawn(move || {
            while matches!(
                receiver.recv_timeout(std::time::Duration::from_secs(60)),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            ) {
                let Some(backend) = weak.upgrade() else {
                    break;
                };
                let result = backend
                    .catalog
                    .lock()
                    .map_err(|_| "Catalog service is unavailable.".to_string())
                    .and_then(|mut catalog| catalog.run_due_backup());
                if let Err(error) = result {
                    eprintln!("Scheduled catalog backup failed: {error}");
                }
            }
        });
        *timer = Some(BackupTimer { stop, handle });
    }
    Ok(())
}

impl Backend {
    pub fn new() -> Result<Arc<Self>, String> {
        let user_data = user_data_path()?;
        let cache_dir = app_cache_path();
        let resources = resource_dir_path();
        Self::new_with_paths(user_data, cache_dir, resources)
    }

    pub fn new_with_paths(
        user_data: PathBuf,
        cache_dir: Option<PathBuf>,
        resources: PathBuf,
    ) -> Result<Arc<Self>, String> {
        let (events, _) = tokio::sync::broadcast::channel(512);
        let tx = events.clone();
        let emit: Arc<dyn Fn(&str, Value) + Send + Sync> = Arc::new(move |channel: &str, payload: Value| {
            let _ = tx.send(BackendEvent {
                channel: channel.to_owned(),
                payload,
            });
        });
        let mut catalog = catalog::CatalogService::new(user_data.clone())?;
        catalog.set_emit(emit.clone());
        let mut develop = develop::DevelopService::new(&user_data)?;
        develop.jobs.set_emitter(emit.clone())?;
        Ok(Arc::new(Self {
            native_catalog_work: Arc::new(tokio::sync::Mutex::new(())),
            catalog: Mutex::new(catalog),
            backup_timer: Mutex::new(None),
            develop: Mutex::new(develop),
            batch: Mutex::new(develop::batch::BatchService::new(emit.clone())),
            native: native::NativeContext::new(user_data, cache_dir, resources, emit),
            events,
            raw_decode_jobs: Arc::new(RawDecodeJobs::default()),
        }))
    }

    pub fn subscribe_events(&self) -> tokio::sync::broadcast::Receiver<BackendEvent> {
        self.events.subscribe()
    }

    pub fn shutdown(&self) {
        if let Ok(mut timer) = self.backup_timer.lock()
            && let Some(timer) = timer.take()
        {
            timer.stop();
        }
        if let Ok(mut batch) = self.batch.lock() {
            batch.stop();
        }
        self.cancel_all_raw_decodes();
    }

    pub fn cancel_all_raw_decodes(&self) {
        if let Ok(active) = self.raw_decode_jobs.0.lock() {
            for cancelled in active.values() {
                cancelled.cancel();
            }
        }
    }

    pub fn cancel_raw_decode(&self, request_id: &str) {
        if let Ok(active) = self.raw_decode_jobs.0.lock()
            && let Some(cancelled) = active.get(request_id)
        {
            cancelled.cancel();
        }
    }

    pub fn resolve_asset_location(&self, request: &Value) -> Result<Value, String> {
        self.catalog
            .lock()
            .map_err(|_| "Catalog service is unavailable.".to_owned())?
            .resolve_asset(request)
    }

    pub fn read_embedded_preview_sync(&self, request: &Value) -> Result<Vec<u8>, String> {
        let location = self.resolve_asset_location(request)?;
        native::read_embedded_preview(&location)
    }

    pub fn read_embedded_preview_with_flip_sync(
        &self,
        request: &Value,
    ) -> Result<Option<native::EmbeddedPreview>, String> {
        let location = self.resolve_asset_location(request)?;
        native::read_embedded_preview_with_flip(&location)
    }

    pub fn read_asset_bytes_sync(
        &self,
        request: &Value,
        head: Option<usize>,
    ) -> Result<Vec<u8>, String> {
        let location = self.resolve_asset_location(request)?;
        native::read_asset_bytes(&location, head)
    }

    pub async fn invoke_with_dialogs(
        self: &Arc<Self>,
        channel: &str,
        mut args: Value,
    ) -> Result<Value, String> {
        if channel == "darkroom:catalog-relink-files-prepare" {
            let selected = rfd::AsyncFileDialog::new()
                .set_title("Choose files to relink")
                .pick_files()
                .await;
            args.as_array_mut()
                .ok_or("Desktop arguments are invalid.")?
                .push(selected.map_or(Value::Null, |items| {
                    json!(items.iter().map(|file| file.path()).collect::<Vec<_>>())
                }));
        }
        if matches!(
            channel,
            "darkroom:catalog-admin-validate-package" | "darkroom:catalog-admin-import-as-new"
        ) {
            let directory = rfd::AsyncFileDialog::new()
                .set_title("Choose catalog package")
                .pick_folder()
                .await;
            let Some(directory) = directory else {
                return Ok(Value::Null);
            };
            args.as_array_mut()
                .ok_or("Desktop arguments are invalid.")?
                .push(json!(directory.path()));
        }
        if channel == "darkroom:catalog-admin-export" {
            let destination = rfd::AsyncFileDialog::new()
                .set_title("Export catalog package")
                .set_file_name("Darkroom catalog")
                .save_file()
                .await;
            let Some(destination) = destination else {
                return Ok(Value::Null);
            };
            args.as_array_mut()
                .ok_or("Desktop arguments are invalid.")?
                .push(json!(destination.path()));
        }
        if matches!(
            channel,
            "darkroom:catalog-create" | "darkroom:catalog-add-root" | "darkroom:catalog-relink-root"
        ) {
            #[cfg(feature = "diagnostics")]
            if let Some(folder) = std::env::var_os("DARKROOM_SMOKE_PHOTOS") {
                args.as_array_mut()
                    .ok_or("Desktop arguments are invalid.")?
                    .push(json!(PathBuf::from(folder)));
                return invoke_backend(self.clone(), channel.to_owned(), args).await;
            }
            let folder = rfd::AsyncFileDialog::new()
                .set_title("Choose photo folder")
                .pick_folder()
                .await;
            args.as_array_mut()
                .ok_or("Desktop arguments are invalid.")?
                .push(folder.map_or(Value::Null, |v| json!(v.path())));
        }
        invoke_backend(self.clone(), channel.to_owned(), args).await
    }

    pub async fn invoke(self: &Arc<Self>, channel: &str, args: Value) -> Result<Value, String> {
        invoke_backend(self.clone(), channel.to_owned(), args).await
    }

    pub async fn decode_standard_async(
        self: &Arc<Self>,
        request_id: String,
        request: Value,
        options: native::StandardDecodeOptions,
    ) -> Result<(Vec<u8>, Option<String>), String> {
        let cancelled = Arc::new(RawDecodeCancellation::default());
        {
            let mut active = self
                .raw_decode_jobs
                .0
                .lock()
                .map_err(|_| "Image decoder is unavailable.")?;
            if active.contains_key(&request_id) {
                return Err("Image decode request id is already active.".into());
            }
            active.insert(request_id.clone(), cancelled.clone());
        }
        let job = RawDecodeJob {
            id: request_id,
            cancelled,
            jobs: self.raw_decode_jobs.clone(),
        };
        let backend = self.clone();
        let generation = GPU_GENERATION.load(Ordering::Acquire);
        let decoded = tokio::task::spawn_blocking(move || {
            let job = job;
            if job.cancelled.requested.load(Ordering::Relaxed) {
                return Err("Image decode was cancelled.".into());
            }
            let location = backend
                .catalog
                .lock()
                .map_err(|_| "Catalog service is unavailable.")?
                .resolve_asset(&request)?;
            native::decode_standard(&location, &options, &job.cancelled.requested)
        })
        .await
        .map_err(|e| e.to_string())??;
        if let Some(handle) = &decoded.1 {
            spawn_prepare_source(handle.clone(), generation);
        }
        Ok(decoded)
    }

    pub async fn decode_libraw_async(
        self: &Arc<Self>,
        request_id: String,
        request: Value,
        options: native::LibRawDecodeOptions,
    ) -> Result<(Vec<u8>, Option<String>), String> {
        let cancelled = Arc::new(RawDecodeCancellation::default());
        {
            let mut active = self
                .raw_decode_jobs
                .0
                .lock()
                .map_err(|_| "RAW decoder is unavailable.")?;
            if active.contains_key(&request_id) {
                return Err("RAW decode request id is already active.".into());
            }
            active.insert(request_id.clone(), cancelled.clone());
        }
        let job = RawDecodeJob {
            id: request_id,
            cancelled,
            jobs: self.raw_decode_jobs.clone(),
        };
        let permit = nef_decode_queue()
            .acquire(options.priority(), &job.cancelled)
            .await?;
        let backend = self.clone();
        let generation = GPU_GENERATION.load(Ordering::Acquire);
        let decoded = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let job = job;
            if job.cancelled.requested.load(Ordering::Relaxed) {
                return Err("RAW decode was cancelled.".into());
            }
            let location = backend
                .catalog
                .lock()
                .map_err(|_| "Catalog service is unavailable.")?
                .resolve_asset(&request)?;
            native::decode_libraw(&location, &options, &job.cancelled.requested, &backend.native)
        })
        .await
        .map_err(|e| e.to_string())??;
        if let Some(handle) = &decoded.1 {
            spawn_prepare_source(handle.clone(), generation);
        }
        Ok(decoded)
    }

    pub async fn decode_nikon_async(
        self: &Arc<Self>,
        request_id: String,
        mut args: Value,
    ) -> Result<(Vec<u8>, Option<String>), String> {
        let cancelled = Arc::new(RawDecodeCancellation::default());
        {
            let mut active = self
                .raw_decode_jobs
                .0
                .lock()
                .map_err(|_| "RAW decoder is unavailable.")?;
            if active.contains_key(&request_id) {
                return Err("RAW decode request id is already active.".into());
            }
            active.insert(request_id.clone(), cancelled.clone());
        }
        let job = RawDecodeJob {
            id: request_id,
            cancelled: cancelled.clone(),
            jobs: self.raw_decode_jobs.clone(),
        };
        let priority = args[1]
            .get("priority")
            .and_then(Value::as_i64)
            .unwrap_or(0)
            .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        let permit = nef_decode_queue().acquire(priority, &cancelled).await?;
        let backend = self.clone();
        let generation = GPU_GENERATION.load(Ordering::Acquire);
        let decoded = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let _job = job;
            if cancelled.requested.load(Ordering::Relaxed) {
                return Err("Nikon decode was cancelled.".into());
            }
            let location = backend
                .catalog
                .lock()
                .map_err(|_| "Catalog service is unavailable.")?
                .resolve_asset(&args[0])?;
            args.as_array_mut().unwrap().push(location);
            native::decode_asset_binary(
                args.as_array().unwrap(),
                &backend.native,
                Some(&cancelled.requested),
            )
        })
        .await
        .map_err(|e| e.to_string())??;
        if let Some(handle) = &decoded.1 {
            spawn_prepare_source(handle.clone(), generation);
        }
        Ok(decoded)
    }

    pub fn encode_export_sync(&self, args: &[Value], pixels: Vec<u8>) -> Result<Value, String> {
        native::encode_export_raw(args, pixels, &self.native)
    }
}

pub async fn invoke_backend(
    backend: Arc<Backend>,
    channel: String,
    mut args: Value,
) -> Result<Value, String> {
    if channel == "darkroom:catalog-analyze-metadata" {
        let plan = backend
            .catalog
            .lock()
            .map_err(|_| "Catalog service is unavailable.")?
            .prepare_metadata_analysis(&args[0])?;
        return tokio::task::spawn_blocking(move || catalog::run_metadata_analysis(plan))
            .await
            .map_err(|e| e.to_string())?;
    }
    if channel == "darkroom:catalog-cancel-metadata-analysis" {
        return backend
            .catalog
            .lock()
            .map_err(|_| "Catalog service is unavailable.")?
            .cancel_metadata_analysis(&args[0]);
    }
    if channel == "darkroom:develop-defaults-install" {
        return tokio::task::spawn_blocking(move || {
            develop::default_install::install(backend, args[0].clone())
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    if channel == "darkroom:develop-defaults-cancel" {
        return develop::default_install::cancel(&args[0]);
    }
    if channel == "darkroom:develop-defaults-installed" {
        return develop::default_install::installed(
            &mut *backend
                .catalog
                .lock()
                .map_err(|_| "Catalog service is unavailable.")?,
            &args[0],
        );
    }
    if channel == "darkroom:catalog-import-run" {
        let task = backend
            .catalog
            .lock()
            .map_err(|_| "Catalog service is unavailable.")?
            .begin_import(&args[0])?;
        return tokio::task::spawn_blocking(move || task.wait())
            .await
            .map_err(|e| e.to_string())?;
    }
    if channel == "darkroom:catalog-trash-exact-duplicates" {
        let _work = backend.native_catalog_work.clone().lock_owned().await;
        let plan = backend
            .catalog
            .lock()
            .map_err(|_| "Catalog service is unavailable.")?
            .prepare_exact_duplicate_trash(&args[0])?;
        return tokio::task::spawn_blocking(move || catalog::run_exact_duplicate_trash(plan))
            .await
            .map_err(|e| e.to_string())?;
    }
    if matches!(
        channel.as_str(),
        "darkroom:catalog-fingerprint-start"
            | "darkroom:catalog-fingerprint-resume"
            | "darkroom:catalog-fingerprint-recover"
    ) {
        let mut progress = backend
            .catalog
            .lock()
            .map_err(|_| "Catalog service is unavailable.")?
            .dispatch(&channel, args.clone())?;
        args[0]["operationId"] = progress["operationId"].clone();
        while progress["state"] == "planned" || progress["state"] == "running" {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            progress = backend
                .catalog
                .lock()
                .map_err(|_| "Catalog service is unavailable.")?
                .dispatch("darkroom:catalog-fingerprint-status", args.clone())?;
        }
        return Ok(progress);
    }
    if channel == "darkroom:develop-clipboard-write" {
        develop::clipboard::write_payload(&args[0])?;
        return native::handle(
            "darkroom:develop-clipboard-groups-set",
            json!([args[0]["selectedGroups"]]),
            &backend.native,
        )
        .await;
    }
    if channel == "darkroom:develop-clipboard-read" {
        return develop::clipboard::read();
    }
    if channel.starts_with("darkroom:develop-batch-") {
        return tokio::task::spawn_blocking(move || {
            let mut batch = backend
                .batch
                .lock()
                .map_err(|_| "Develop batch service is unavailable.")?;
            let catalog = backend
                .catalog
                .lock()
                .map_err(|_| "Catalog service is unavailable.")?;
            let mut develop = backend
                .develop
                .lock()
                .map_err(|_| "Develop service is unavailable.")?;
            batch.handle(&catalog, &mut develop, &channel, &args[0])
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    if channel == "darkroom:catalog-wait-operation" {
        loop {
            let snapshot = backend
                .catalog
                .lock()
                .map_err(|_| "Catalog service is unavailable.")?
                .dispatch("darkroom:catalog-get-operation", args.clone())?;
            if snapshot["status"] != "running" {
                return Ok(snapshot);
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    }
    if matches!(
        channel.as_str(),
        "darkroom:catalog-read-asset"
            | "darkroom:catalog-read-asset-head"
            | "darkroom:catalog-stat-asset"
            | "darkroom:catalog-read-sidecar"
            | "darkroom:catalog-write-sidecar"
            | "darkroom:catalog-decode-asset"
    ) {
        let location = backend
            .catalog
            .lock()
            .map_err(|_| "Catalog service is unavailable.")?
            .resolve_asset(&args[0])?;
        args.as_array_mut().unwrap().push(location);
        let started = Instant::now();
        let result = native::handle(&channel, args, &backend.native).await;
        timing(format_args!("{channel}: {} ms", started.elapsed().as_millis()));
        return result;
    }
    if channel == "darkroom:choose-export-destination" {
        let source_backend = backend.clone();
        let request = args[0].clone();
        let sources = tokio::task::spawn_blocking(move || -> Result<Vec<Value>, String> {
            let catalog = source_backend
                .catalog
                .lock()
                .map_err(|_| "Catalog service is unavailable.")?;
            catalog.require_session(&request)?;
            let database = catalog.active_database().ok_or("Catalog is not open.")?;
            let locations = catalog::rows(
                database,
                "SELECT a.asset_id AS assetId,a.relative_path AS relativePath,r.canonical_path AS canonicalRootPath FROM assets a JOIN roots r ON r.catalog_id=a.catalog_id AND r.root_id=a.root_id WHERE a.catalog_id=? AND a.health='present' AND r.health='online'",
                catalog::values(&[&request["catalogId"]]),
            )?;
            locations
                .into_iter()
                .map(|location| {
                    let path = native::resolve_asset_path(&location)?;
                    Ok(json!({"path": path, "assetId": location["assetId"]}))
                })
                .collect()
        })
        .await
        .map_err(|e| e.to_string())??;
        args.as_array_mut().unwrap().push(json!(sources));
    }
    if channel.starts_with("darkroom:develop-presets-")
        || channel.starts_with("darkroom:camera-profiles-")
        || channel.starts_with("darkroom:develop-defaults-")
        || channel.starts_with("darkroom:develop-asset-")
        || channel.starts_with("darkroom:develop-jobs-")
    {
        return tokio::task::spawn_blocking(move || {
            backend
                .develop
                .lock()
                .map_err(|_| "Develop service is unavailable.")?
                .handle(&channel, args.as_array().unwrap())
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    if channel.starts_with("darkroom:catalog-") || channel.starts_with("darkroom:develop-history-")
    {
        let _native_work = if matches!(
            channel.as_str(),
            "darkroom:catalog-bootstrap"
                | "darkroom:catalog-create"
                | "darkroom:catalog-open"
                | "darkroom:catalog-switch"
                | "darkroom:catalog-close"
                | "darkroom:catalog-relink-root"
        ) || channel.starts_with("darkroom:catalog-admin-")
        {
            Some(backend.native_catalog_work.clone().lock_owned().await)
        } else {
            None
        };
        tokio::task::spawn_blocking(move || {
            if matches!(
                channel.as_str(),
                "darkroom:catalog-bootstrap"
                    | "darkroom:catalog-create"
                    | "darkroom:catalog-open"
                    | "darkroom:catalog-switch"
                    | "darkroom:catalog-close"
            ) || channel.starts_with("darkroom:catalog-admin-")
            {
                let mut batch = backend
                    .batch
                    .lock()
                    .map_err(|_| "Develop batch service is unavailable.")?;
                batch.stop();
                let mut catalog = backend
                    .catalog
                    .lock()
                    .map_err(|_| "Catalog service is unavailable.")?;
                let result = catalog.dispatch(&channel, args);
                let registry = backend
                    .develop
                    .lock()
                    .map_err(|_| "Develop service is unavailable.")?
                    .profiles
                    .list();
                let resumed = batch.resume(&catalog, registry);
                drop(catalog);
                drop(batch);
                let synced = sync_backup_timer(&backend);
                if result.is_ok() {
                    resumed?;
                    synced?;
                }
                result
            } else {
                let result = backend
                    .catalog
                    .lock()
                    .map_err(|_| "Catalog service is unavailable.".to_owned())?
                    .dispatch(&channel, args);
                if result.is_ok() && channel == "darkroom:develop-history-commit" {
                    backend
                        .batch
                        .lock()
                        .map_err(|_| "Develop batch service is unavailable.")?
                        .wake();
                }
                result
            }
        })
        .await
        .map_err(|e| e.to_string())?
    } else {
        native::handle(&channel, args, &backend.native).await
    }
}

struct DecodeWaiter {
    priority: i32,
    seq: u64,
    tx: tokio::sync::oneshot::Sender<()>,
}

impl PartialEq for DecodeWaiter {
    fn eq(&self, other: &Self) -> bool {
        self.priority == other.priority && self.seq == other.seq
    }
}
impl Eq for DecodeWaiter {}
impl PartialOrd for DecodeWaiter {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for DecodeWaiter {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.priority, Reverse(self.seq)).cmp(&(other.priority, Reverse(other.seq)))
    }
}

struct PriorityDecodeQueueState {
    available: usize,
    next_seq: u64,
    waiters: BinaryHeap<DecodeWaiter>,
}

struct PriorityDecodeQueue {
    state: Mutex<PriorityDecodeQueueState>,
}

struct PriorityDecodePermit {
    queue: &'static PriorityDecodeQueue,
}

impl Drop for PriorityDecodePermit {
    fn drop(&mut self) {
        self.queue.release();
    }
}

impl PriorityDecodeQueue {
    fn new(permits: usize) -> Self {
        Self {
            state: Mutex::new(PriorityDecodeQueueState {
                available: permits,
                next_seq: 0,
                waiters: BinaryHeap::new(),
            }),
        }
    }

    async fn acquire(
        &'static self,
        priority: i32,
        cancelled: &RawDecodeCancellation,
    ) -> Result<PriorityDecodePermit, String> {
        if cancelled.requested.load(Ordering::Relaxed) {
            return Err("RAW decode was cancelled.".into());
        }
        let rx = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| "RAW decode queue is unavailable.")?;
            if state.available > 0 {
                state.available -= 1;
                return Ok(PriorityDecodePermit { queue: self });
            }
            let seq = state.next_seq;
            state.next_seq = state.next_seq.wrapping_add(1);
            let (tx, rx) = tokio::sync::oneshot::channel();
            state.waiters.push(DecodeWaiter { priority, seq, tx });
            rx
        };
        let mut rx = rx;
        tokio::select! {
            biased;
            _ = cancelled.queued.notified() => {
                if rx.try_recv().is_ok() {
                    self.release();
                }
                Err("RAW decode was cancelled.".into())
            }
            res = &mut rx => {
                res.map_err(|_| "RAW decode queue was closed.".to_owned())?;
                if cancelled.requested.load(Ordering::Relaxed) {
                    self.release();
                    return Err("RAW decode was cancelled.".into());
                }
                Ok(PriorityDecodePermit { queue: self })
            }
        }
    }

    fn release(&self) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        while let Some(waiter) = state.waiters.pop() {
            if waiter.tx.send(()).is_ok() {
                return;
            }
        }
        state.available += 1;
    }
}

fn nef_decode_queue() -> &'static PriorityDecodeQueue {
    static QUEUE: OnceLock<PriorityDecodeQueue> = OnceLock::new();
    QUEUE.get_or_init(|| PriorityDecodeQueue::new(2))
}

/// Prints stage timings to stderr when DARKROOM_TIMING is set.
pub fn timing(message: std::fmt::Arguments) {
    static START: std::sync::OnceLock<Option<Instant>> = std::sync::OnceLock::new();
    if let Some(start) =
        START.get_or_init(|| std::env::var_os("DARKROOM_TIMING").map(|_| Instant::now()))
    {
        eprintln!("[{:>7} ms] {message}", start.elapsed().as_millis());
    }
}

#[derive(Default)]
struct RawDecodeJobs(Mutex<HashMap<String, Arc<RawDecodeCancellation>>>);

#[derive(Default)]
struct RawDecodeCancellation {
    requested: AtomicBool,
    queued: tokio::sync::Notify,
}

impl RawDecodeCancellation {
    fn cancel(&self) {
        self.requested.store(true, Ordering::Relaxed);
        self.queued.notify_one();
    }
}

struct RawDecodeJob {
    id: String,
    cancelled: Arc<RawDecodeCancellation>,
    jobs: Arc<RawDecodeJobs>,
}

impl Drop for RawDecodeJob {
    fn drop(&mut self) {
        self.cancelled.cancel();
        if let Ok(mut jobs) = self.jobs.0.lock() {
            jobs.remove(&self.id);
        }
    }
}

pub const RAW_SOURCE_LIMIT: usize = 512 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NativeSourceFormat {
    Rgb16,
    Rgb8,
    Rgba8,
}

impl NativeSourceFormat {
    pub fn spec_format(self) -> &'static str {
        match self {
            Self::Rgb16 => "rgb16uint",
            Self::Rgb8 => "rgb8unorm",
            Self::Rgba8 => "rgba8unorm",
        }
    }

    pub fn bytes_per_pixel(self) -> u64 {
        match self {
            Self::Rgb16 => 6,
            Self::Rgb8 => 3,
            Self::Rgba8 => 4,
        }
    }
}

pub struct RawSource {
    pub width: u32,
    pub height: u32,
    pub format: NativeSourceFormat,
    pub data: Vec<u8>,
}

#[derive(Default)]
pub struct RawSources {
    entries: HashMap<String, Arc<RawSource>>,
    lru: VecDeque<String>,
    bytes: usize,
}

impl RawSources {
    pub fn insert(&mut self, handle: String, source: RawSource) -> Arc<RawSource> {
        let arc = Arc::new(source);
        self.insert_arc(handle, Arc::clone(&arc));
        arc
    }

    pub fn insert_arc(&mut self, handle: String, source: Arc<RawSource>) {
        let size = source.data.len();
        if let Some(old) = self.entries.remove(&handle) {
            self.bytes -= old.data.len();
            self.lru.retain(|key| key != &handle);
        }
        while self.bytes + size > RAW_SOURCE_LIMIT {
            let Some(oldest) = self.lru.pop_front() else {
                break;
            };
            if let Some(old) = self.entries.remove(&oldest) {
                self.bytes -= old.data.len();
            }
        }
        self.bytes += size;
        self.entries.insert(handle.clone(), source);
        self.lru.push_back(handle);
    }

    pub fn get(&mut self, handle: &str) -> Option<Arc<RawSource>> {
        let source = Arc::clone(self.entries.get(handle)?);
        self.lru.retain(|key| key != handle);
        self.lru.push_back(handle.to_owned());
        Some(source)
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.lru.clear();
        self.bytes = 0;
    }
}

static RAW_SOURCES: std::sync::OnceLock<Mutex<RawSources>> = std::sync::OnceLock::new();

pub fn raw_sources() -> &'static Mutex<RawSources> {
    RAW_SOURCES.get_or_init(|| Mutex::new(RawSources::default()))
}

struct GpuState {
    generation: u64,
    renderer: Result<gpu::NativeGpu, String>,
}

impl GpuState {
    fn new() -> Self {
        Self {
            generation: GPU_GENERATION.load(Ordering::Acquire),
            renderer: gpu::NativeGpu::new(),
        }
    }

    fn sync_generation(&mut self) -> u64 {
        let generation = GPU_GENERATION.load(Ordering::Acquire);
        if self.generation != generation {
            if let Ok(renderer) = self.renderer.as_mut() {
                renderer.clear_sessions();
            }
            self.generation = generation;
        }
        generation
    }
}

static GPU: std::sync::OnceLock<Mutex<GpuState>> = std::sync::OnceLock::new();
static GPU_GENERATION: AtomicU64 = AtomicU64::new(0);
static GPU_QUEUE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

pub fn reset_gpu_sessions() {
    GPU_GENERATION.fetch_add(1, Ordering::AcqRel);
    if let Ok(mut sources) = raw_sources().lock() {
        sources.clear();
    }
    if let Some(gpu) = GPU.get() {
        std::thread::spawn(move || {
            if let Ok(mut state) = gpu.lock() {
                state.sync_generation();
            }
        });
    }
}

pub fn spawn_prepare_source(handle: String, generation: u64) {
    tokio::task::spawn_blocking(move || {
        let started = Instant::now();
        if GPU_GENERATION.load(Ordering::Acquire) != generation {
            return;
        }
        let source = raw_sources()
            .lock()
            .ok()
            .and_then(|mut sources| sources.get(&handle));
        let Some(source) = source else {
            return;
        };
        let (wgpu_format, bpp, expanded) = gpu::expand_source_for_gpu(&source, true);
        let Ok(mut state) = GPU.get_or_init(|| Mutex::new(GpuState::new())).lock() else {
            return;
        };
        if state.sync_generation() != generation {
            return;
        }
        if let Ok(renderer) = state.renderer.as_mut()
            && let Err(error) = renderer.prepare_source_expanded(
                handle,
                source.format,
                source.width,
                source.height,
                true,
                wgpu_format,
                bpp,
                &expanded,
            )
        {
            eprintln!("Could not prepare native source: {error}");
        }
        timing(format_args!(
            "prepare source texture: {} ms",
            started.elapsed().as_millis()
        ));
    });
}

pub fn execute_gpu_batch_sync(batch: gpu::Batch, payload: &[u8]) -> Result<Vec<u8>, String> {
    let generation = GPU_GENERATION.load(Ordering::Acquire);
    let mut state = GPU
        .get_or_init(|| Mutex::new(GpuState::new()))
        .lock()
        .map_err(|_| "Native renderer is unavailable.")?;
    if state.sync_generation() != generation {
        return Err("Native render request belongs to a previous document.".into());
    }
    let submission = state
        .renderer
        .as_mut()
        .map_err(|e| e.clone())?
        .submit_batch(batch, payload, raw_sources())?;
    drop(state);
    let result = match submission {
        gpu::NativeGpuSubmission::Complete(bytes) => Ok(bytes),
        gpu::NativeGpuSubmission::Readback(mut readback) => {
            let result = readback.read();
            let mut state = GPU
                .get()
                .unwrap()
                .lock()
                .map_err(|_| "Native renderer is unavailable.")?;
            if state.sync_generation() != generation {
                return Err("Native render request belongs to a previous document.".into());
            }
            state
                .renderer
                .as_mut()
                .map_err(|e| e.clone())?
                .complete_readback(readback, result)
        }
    };
    if GPU_GENERATION.load(Ordering::Acquire) != generation {
        return Err("Native render request belongs to a previous document.".into());
    }
    result
}

pub async fn execute_gpu_batch_async(
    batch: gpu::Batch,
    payload: Vec<u8>,
) -> Result<Vec<u8>, String> {
    let permit = GPU_QUEUE.acquire().await.map_err(|e| e.to_string())?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        execute_gpu_batch_sync(batch, &payload)
    })
    .await
    .map_err(|e| e.to_string())?
}

pub fn gpu_info_sync() -> Result<gpu::NativeGpuInfo, String> {
    let mut state = GPU
        .get_or_init(|| Mutex::new(GpuState::new()))
        .lock()
        .map_err(|_| "Native renderer is unavailable.")?;
    state.sync_generation();
    Ok(state.renderer.as_ref().map_err(|e| e.clone())?.info())
}

#[cfg(feature = "diagnostics")]
pub fn run_backend_console() -> Result<(), String> {
    use std::io::{BufRead, Write};
    let backend = Backend::new()?;
    let mut events = backend.subscribe_events();
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    runtime.spawn(async move {
        while let Ok(event) = events.recv().await {
            eprintln!(
                "{}",
                json!({"event": event.channel, "payload": event.payload})
            );
        }
    });
    for line in std::io::stdin().lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        let request: Value = serde_json::from_str(&line).map_err(|e| e.to_string())?;
        let channel = request["channel"]
            .as_str()
            .ok_or("Missing diagnostic channel.")?
            .to_owned();
        let started = std::time::Instant::now();
        let result = runtime.block_on(invoke_backend(
            backend.clone(),
            channel,
            request["args"].clone(),
        ));
        let elapsed = started.elapsed().as_secs_f64() * 1000.0;
        let response = match result {
            Ok(value) => json!({"id": request["id"], "value": value, "elapsedMs": elapsed}),
            Err(error) => json!({"id": request["id"], "error": error, "elapsedMs": elapsed}),
        };
        println!("{response}");
        std::io::stdout().flush().map_err(|e| e.to_string())?;
    }
    backend.shutdown();
    Ok(())
}

#[cfg(test)]
pub static RAW_SOURCES_TEST_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_sources_evict_oldest_and_reset_with_gpu_sessions() {
        let _guard = RAW_SOURCES_TEST_LOCK.lock().unwrap();
        let mut sources = raw_sources().lock().unwrap();
        sources.clear();
        for index in 0..5 {
            sources.insert(
                index.to_string(),
                RawSource {
                    width: 1,
                    height: 1,
                    format: NativeSourceFormat::Rgb16,
                    data: vec![index as u8; 128 * 1024 * 1024],
                },
            );
        }
        assert!(sources.get("0").is_none());
        assert!(sources.get("1").is_some());

        drop(sources);
        reset_gpu_sessions();
        assert!(raw_sources().lock().unwrap().entries.is_empty());
    }

    #[test]
    fn priority_decode_queue_serves_higher_priority_first() {
        static TEST_QUEUE: OnceLock<PriorityDecodeQueue> = OnceLock::new();
        let queue = TEST_QUEUE.get_or_init(|| PriorityDecodeQueue::new(1));
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let order = Arc::new(Mutex::new(Vec::<&'static str>::new()));
            let cancel_hold = RawDecodeCancellation::default();
            let holder = queue.acquire(0, &cancel_hold).await.unwrap();

            let order_low = order.clone();
            let low = tokio::spawn(async move {
                let c = RawDecodeCancellation::default();
                let _p = queue.acquire(-10, &c).await.unwrap();
                order_low.lock().unwrap().push("low");
            });

            tokio::task::yield_now().await;

            let order_high = order.clone();
            let high = tokio::spawn(async move {
                let c = RawDecodeCancellation::default();
                let _p = queue.acquire(200, &c).await.unwrap();
                order_high.lock().unwrap().push("high");
            });

            while queue.state.lock().unwrap().waiters.len() < 2 {
                tokio::task::yield_now().await;
            }
            drop(holder);
            low.await.unwrap();
            high.await.unwrap();

            assert_eq!(*order.lock().unwrap(), vec!["high", "low"]);
        });
    }

    #[test]
    fn v3_pipeline_renders_demo_jpeg_and_computes_histogram_and_auto_tone() {
        let demo = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../public/demo/mountain-dawn.jpg");
        let bytes = std::fs::read(&demo).expect("read demo jpeg");
        let img = image::load_from_memory(&bytes).expect("decode demo jpeg");
        let rgb = img.to_rgb8();
        let (w, h) = rgb.dimensions();
        let raw = Arc::new(RawSource {
            width: w,
            height: h,
            format: NativeSourceFormat::Rgb8,
            data: rgb.into_raw(),
        });
        let source = v3::RenderSource {
            id: "test-demo".into(),
            width: w,
            height: h,
            bits: 8,
            exif_orientation: 1,
            color: v3::RenderSourceColor::default(),
            pixels: v3::RenderSourcePixels::Owned(raw),
        };
        let mut doc = v3::DevelopDocumentV3::default();
        doc.tone.basic.exposure = 0.45;
        doc.tone.basic.contrast = 12.0;
        doc.color.global.vibrance = 18.0;
        doc.presence.clarity = 15.0;
        doc.effects.post_crop.vignette = -20.0;

        let engine = v3::V3RenderEngine::new();
        let req = v3::renderer::RenderRequest {
            output_width: 640,
            output_height: 427,
            region: None,
            quality: v3::RenderQuality::Preview,
            pixel_format: v3::OutputPixelFormat::Bgra8,
            compute_histogram: true,
            sampled_histogram: false,
            want_tone_input: true,
            want_scene_headroom: true,
        };
        let res = engine
            .render("unit-test", &source, &doc, &req, &HashMap::new())
            .expect("v3 render succeeds");
        assert_eq!(res.width, 640);
        assert_eq!(res.height, 427);
        assert_eq!(res.pixels.len(), 640 * 427 * 4);
        assert!(res.pixels.iter().any(|&b| b > 20 && b < 240));
        let hist = res.analysis.expect("histogram computed");
        assert_eq!(hist.pixel_count, 640 * 427);
        if let Some(tone_in) = res.tone_input_rgba32f {
            let prop = v3::analyze_tone_input_and_propose_auto_tone(&tone_in);
            assert!(matches!(prop, v3::AutoToneProposal::Proposal(_)));
        }
        engine.release_session("unit-test");
    }

    #[test]
    fn xmp_v3_roundtrip_preserves_edits() {
        let mut doc = v3::DevelopDocumentV3::default();
        doc.tone.basic.exposure = 1.25;
        doc.color.global.saturation = -15.0;
        doc.presence.dehaze = 22.0;
        let xml = v3::xmp::serialize_develop_xmp(
            &doc,
            Some(4),
            Some("green"),
            Some("Dawn"),
            Some("Mountain sunrise"),
            Some("© Darkroom"),
            &["landscape".into(), "dawn".into()],
        );
        let parsed = v3::xmp::parse_develop_xmp(&xml).expect("parse v3 xmp");
        assert!((parsed.tone.basic.exposure - 1.25).abs() < 1e-6);
        assert!((parsed.color.global.saturation - (-15.0)).abs() < 1e-6);
        assert!((parsed.presence.dehaze - 22.0).abs() < 1e-6);
    }

    #[test]
    fn library_query_filters_sorts_and_collapses_stacks() {
        let entries = vec![
            library_query::CatalogEntry {
                id: "e1".into(),
                asset_id: "a1".into(),
                root_id: "r1".into(),
                name: "Café_01.jpg".into(),
                display_name: None,
                relative_path: "trip/Café_01.jpg".into(),
                extension: ".jpg".into(),
                size: 1000,
                last_modified: 200,
                width: Some(4000),
                height: Some(3000),
                health: "present".into(),
                kind: "original".into(),
                asset_revision: Some(1),
                fingerprint_status: Some("valid".into()),
                fingerprint_sha256: Some("abc".into()),
            },
            library_query::CatalogEntry {
                id: "e2".into(),
                asset_id: "a2".into(),
                root_id: "r1".into(),
                name: "DSC_0002.NEF".into(),
                display_name: None,
                relative_path: "trip/DSC_0002.NEF".into(),
                extension: ".nef".into(),
                size: 2000,
                last_modified: 100,
                width: Some(6000),
                height: Some(4000),
                health: "present".into(),
                kind: "original".into(),
                asset_revision: Some(1),
                fingerprint_status: Some("valid".into()),
                fingerprint_sha256: Some("def".into()),
            },
        ];
        let mut meta = HashMap::new();
        meta.insert(
            "e1".into(),
            library_query::EntryMetadata {
                pick: "pick".into(),
                rating: 5,
                color_label: Some("green".into()),
                ..Default::default()
            },
        );
        let mut ws = library_query::LibraryWorkspaceState::default();
        ws.stacks.push(library_query::PhotoStack {
            id: "s1".into(),
            cover_entry_id: "e1".into(),
            member_entry_ids: vec!["e1".into(), "e2".into()],
        });
        let settings = library_query::LibraryViewSettings::default();
        let res = library_query::resolve_library_result(
            &entries,
            &meta,
            &std::collections::HashSet::new(),
            &ws,
            &library_query::CatalogView::All,
            &settings,
        );
        assert_eq!(res.viewer_entry_ids, vec!["e1", "e2"]);
        assert_eq!(res.visible_entry_ids, vec!["e1"]);
        assert_eq!(res.stack_counts.get("e1"), Some(&2));

        let mut search_settings = settings.clone();
        search_settings.text_query = "cafe".into();
        let search_res = library_query::resolve_library_result(
            &entries,
            &meta,
            &std::collections::HashSet::new(),
            &ws,
            &library_query::CatalogView::All,
            &search_settings,
        );
        assert_eq!(search_res.viewer_entry_ids, vec!["e1"]);
    }
}
