use super::download::download_for_staging;
use super::helper::spawn_portable_swap_helper;
use super::manifest::fetch_update_manifest;
use super::swap::is_dir_writable;
use super::types::AppUpdateStatus;
use super::types::UpdateDownloadProgress;
use super::types::UpdateManifest;
use super::types::UpdaterEventEmitter;
use super::version::compare_semver;
use super::version::test_manifest_url_override;
use crate::core::RecoverLock;
use crate::core::vault::Result;
use serde_json::json;
use std::cmp::Ordering as CmpOrdering;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

#[derive(Clone, Debug)]
pub(super) struct UpdaterInnerState {
    pub(super) install_on_exit: bool,
    pub(super) staged_digest: Option<String>,
    pub(super) available_update: Option<UpdateManifest>,
    pub(super) download_state: String,
    pub(super) progress: Option<UpdateDownloadProgress>,
    pub(super) staged_path: Option<PathBuf>,
    pub(super) staged_version: Option<String>,
    pub(super) just_updated_from: Option<String>,
    pub(super) last_error: Option<String>,
}

impl Default for UpdaterInnerState {
    fn default() -> Self {
        Self {
            install_on_exit: false,
            staged_digest: None,
            available_update: None,
            download_state: "idle".to_owned(),
            progress: None,
            staged_path: None,
            staged_version: None,
            just_updated_from: None,
            last_error: None,
        }
    }
}

impl UpdaterInnerState {
    pub(super) fn accept_manifest(&mut self, manifest: UpdateManifest, stage_exists: bool) {
        let same = stage_exists
            && self.staged_digest.is_some()
            && self.staged_version.as_ref() == Some(&manifest.version)
            && self.available_update.as_ref().is_some_and(|old| {
                old.version == manifest.version
                    && old.sha256 == manifest.sha256
                    && old.download_url == manifest.download_url
                    && old.size_bytes == manifest.size_bytes
            });
        if !same {
            if self.staged_path.is_some() {
                self.install_on_exit = false;
            }
            self.staged_path = None;
            self.staged_digest = None;
            self.staged_version = None;
            self.progress = None;
        }
        self.download_state = if same { "ready" } else { "idle" }.into();
        self.available_update = Some(manifest);
        self.last_error = None;
    }
}

/// Central thread-safe portable auto-updater manager held inside `AppState`.
pub struct UpdaterManager {
    pub(super) inner: Mutex<UpdaterInnerState>,
    pub(super) active_cancel: Mutex<Option<Arc<AtomicBool>>>,
    pub(super) download_lock: tokio::sync::Semaphore,
}

// Held inside the operation semaphore's lifetime. Dropping an IPC future
// must retire its cancellation token and leave a usable state for the next call.
struct Pending<'a>(&'a UpdaterManager);

#[cfg(test)]
#[tokio::test]
async fn dropping_pending_operation_retires_token_and_unlocks_state() {
    let manager = UpdaterManager::new();
    for stage in ["checking", "downloading", "verifying"] {
        let token = Arc::new(AtomicBool::new(false));
        let mut work = Box::pin(async {
            let _permit = manager.download_lock.try_acquire().unwrap();
            let _pending = Pending(&manager);
            manager.inner.lock().unwrap().download_state = stage.into();
            *manager.active_cancel.lock().unwrap() = Some(token.clone());
            std::future::pending::<()>().await;
        });
        tokio::select! {
            biased;
            _ = &mut work => panic!("fixture completed"),
            _ = tokio::task::yield_now() => {}
        }
        drop(work);
        assert!(token.load(Ordering::Acquire));
        assert!(manager.active_cancel.lock().unwrap().is_none());
        assert_eq!(manager.inner.lock().unwrap().download_state, "idle");
        assert!(manager.download_lock.try_acquire().is_ok());
    }
}

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        if let Some(token) = self.0.active_cancel.lock().or_recover().take() {
            token.store(true, Ordering::Release);
        }
        let mut state = self.0.inner.lock().or_recover();
        if matches!(
            state.download_state.as_str(),
            "checking" | "downloading" | "verifying"
        ) {
            state.download_state = "idle".into();
            state.progress = None;
        }
    }
}

impl Default for UpdaterManager {
    fn default() -> Self {
        Self::new()
    }
}

impl UpdaterManager {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(UpdaterInnerState::default()),
            active_cancel: Mutex::new(None),
            download_lock: tokio::sync::Semaphore::new(1),
        }
    }

    pub fn set_just_updated_from(&self, old_version: Option<String>) {
        if let Ok(mut g) = self.inner.lock() {
            g.just_updated_from = old_version.filter(|s| !s.trim().is_empty());
        }
    }

    pub fn set_install_on_exit(&self, enabled: bool) {
        self.inner.lock().or_recover().install_on_exit = enabled;
    }
    /// Exit-mode is session-scoped and only a verified, still-current package can be applied.
    pub fn install_pending(
        &self,
        data_dir: &Path,
        install_dir: &Path,
        relaunch: bool,
    ) -> Result<bool> {
        let Ok(_operation) = self.download_lock.try_acquire() else {
            return if relaunch {
                Err("更新任务正在进行".into())
            } else {
                Ok(false)
            };
        };
        let g = self.inner.lock().or_recover().clone();
        if !relaunch && !g.install_on_exit {
            return Ok(false);
        }
        let (Some(root), Some(digest), Some(version)) =
            (&g.staged_path, &g.staged_digest, &g.staged_version)
        else {
            if relaunch {
                return Err("没有待安装更新".into());
            }
            return Ok(false);
        };
        if g.download_state != "ready"
            || !g
                .available_update
                .as_ref()
                .is_some_and(|m| m.version == *version)
        {
            return Err("已暂存版本不是当前更新".into());
        }
        spawn_portable_swap_helper(data_dir, install_dir, root, digest, relaunch)?;
        let mut g = self.inner.lock().or_recover();
        g.install_on_exit = false;
        g.download_state = "installing".into();
        Ok(true)
    }
    pub fn get_staged_info(&self) -> Option<(PathBuf, String)> {
        let g = self.inner.lock().ok()?;
        let path = g.staged_path.clone()?;
        let ver = g.staged_version.clone()?;
        Some((path, ver))
    }

    pub fn get_available_update(&self) -> Option<UpdateManifest> {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.available_update.clone())
    }

    pub fn status_snapshot(
        &self,
        exe_dir: &Path,
        auto_check_updates: bool,
        skipped_version: &str,
        last_checked_at: u64,
        running_profiles_count: usize,
    ) -> AppUpdateStatus {
        let current_version = env!("CARGO_PKG_VERSION").to_owned();
        let g = self.inner.lock().or_recover().clone();
        let update_available = g
            .available_update
            .as_ref()
            .is_some_and(|m| compare_semver(&m.version, &current_version) == CmpOrdering::Greater);
        let has_unskipped_update = update_available
            && g.available_update.as_ref().is_some_and(|m| {
                skipped_version.trim().is_empty()
                    || compare_semver(&m.version, skipped_version) != CmpOrdering::Equal
            });
        AppUpdateStatus {
            install_on_exit: g.install_on_exit,
            current_version,
            last_checked_at,
            auto_check_updates,
            skipped_version: skipped_version.to_owned(),
            available_update: g.available_update,
            update_available,
            has_unskipped_update,
            download_state: g.download_state,
            progress: g.progress,
            staged_path: g.staged_path.map(|p| p.display().to_string()),
            staged_version: g.staged_version,
            install_dir_writable: is_dir_writable(exe_dir),
            just_updated_from: g.just_updated_from,
            running_profiles_count,
            last_error: g.last_error,
        }
    }

    /// Checks for updates using the dual-source manifest strategy (or test loopback override).
    pub async fn check_now(&self) -> Result<UpdateManifest> {
        let _operation = self
            .download_lock
            .acquire()
            .await
            .map_err(|_| "更新服务不可用")?;
        let _pending = Pending(self);
        {
            let mut g = self.inner.lock().or_recover();
            if g.download_state == "installing" {
                return Err("更新正在安装".into());
            }
            if g.download_state == "idle" || g.download_state == "error" {
                g.download_state = "checking".to_owned();
            }
            g.last_error = None;
        }
        let manifest_override = test_manifest_url_override();
        let res = fetch_update_manifest(manifest_override.as_deref()).await;
        match res {
            Ok(manifest) => {
                let path = self.inner.lock().or_recover().staged_path.clone();
                let exists = path.is_some_and(|p| p.is_dir());
                self.inner
                    .lock()
                    .or_recover()
                    .accept_manifest(manifest.clone(), exists);
                Ok(manifest)
            }
            Err(e) => {
                let msg = e.to_string();
                let mut g = self.inner.lock().or_recover();
                if g.download_state == "checking" {
                    g.download_state = "error".to_owned();
                }
                g.last_error = Some(msg.clone());
                Err(msg.into())
            }
        }
    }

    /// Cancels an active download (if any) so its `.part` and staging directory are wiped immediately.
    pub fn cancel_active_download(&self) -> bool {
        if let Ok(guard) = self.active_cancel.lock()
            && let Some(flag) = guard.as_ref()
        {
            flag.store(true, Ordering::Release);
            return true;
        }
        false
    }

    /// Streams, verifies (whole-ZIP SHA-256 + internal `SHA256SUMS.txt`), and stages the available update.
    pub async fn download_and_stage(
        &self,
        data_dir: &Path,
        emitter: Option<UpdaterEventEmitter>,
    ) -> Result<PathBuf> {
        let _dl_guard = self
            .download_lock
            .try_acquire()
            .map_err(|_| "更新任务正在进行")?;
        let _pending = Pending(self);
        if self.inner.lock().or_recover().download_state == "installing" {
            return Err("更新正在安装".into());
        }
        let manifest = self
            .get_available_update()
            .ok_or("当前没有可下载的更新，请先检查更新")?;
        let current_version = env!("CARGO_PKG_VERSION");
        if compare_semver(&manifest.version, current_version) != CmpOrdering::Greater {
            return Err("当前已是最新版本，无需下载".into());
        }

        let cancel = Arc::new(AtomicBool::new(false));
        *self.active_cancel.lock().or_recover() = Some(cancel.clone());

        {
            let mut g = self.inner.lock().or_recover();
            g.staged_digest = None;
            g.download_state = "downloading".to_owned();
            g.last_error = None;
            g.staged_path = None;
            g.staged_version = None;
            g.progress = Some(UpdateDownloadProgress {
                downloaded_bytes: 0,
                total_bytes: (manifest.size_bytes > 0).then_some(manifest.size_bytes),
                speed_bytes_per_sec: 0,
                percent: 0,
                stage: "downloading".to_owned(),
            });
        }

        let allow_test_loopback = test_manifest_url_override().is_some();
        let emitter_cb = emitter.clone();
        let res = download_for_staging(
            data_dir,
            &manifest,
            allow_test_loopback,
            cancel.clone(),
            |prog| {
                if let Ok(mut g) = self.inner.lock() {
                    if prog.stage == "verifying" {
                        g.download_state = "verifying".to_owned();
                    }
                    g.progress = Some(prog.clone());
                }
                if let Some(ref emit) = emitter_cb
                    && let Ok(val) = serde_json::to_value(&prog)
                {
                    emit("app-update-progress", val);
                }
            },
        )
        .await;

        *self.active_cancel.lock().or_recover() = None;
        let res = res.and_then(|verified| {
            if cancel.load(Ordering::Acquire) {
                return Err("CANCELLED".into());
            }
            verified.publish()
        });
        match res {
            Ok((staged_root, digest, bytes)) => {
                let done_prog = UpdateDownloadProgress {
                    downloaded_bytes: bytes,
                    total_bytes: Some(bytes),
                    speed_bytes_per_sec: 0,
                    percent: 100,
                    stage: "ready".to_owned(),
                };
                {
                    let mut g = self.inner.lock().or_recover();
                    g.download_state = "ready".to_owned();
                    g.staged_digest = Some(digest);
                    g.staged_path = Some(staged_root.clone());
                    g.staged_version = Some(manifest.version.clone());
                    g.progress = Some(done_prog.clone());
                    g.last_error = None;
                }
                if let Some(ref emit) = emitter
                    && let Ok(val) = serde_json::to_value(&done_prog)
                {
                    emit("app-update-progress", val);
                }
                Ok(staged_root)
            }
            Err(e) if cancel.load(Ordering::Acquire) || e.to_string() == "CANCELLED" => {
                {
                    let mut g = self.inner.lock().or_recover();
                    g.download_state = "idle".to_owned();
                    g.progress = None;
                    g.staged_path = None;
                    g.staged_version = None;
                    g.last_error = None;
                }
                if let Some(ref emit) = emitter {
                    emit(
                        "app-update-progress",
                        json!({
                            "downloadedBytes": 0,
                            "totalBytes": null,
                            "speedBytesPerSec": 0,
                            "percent": 0,
                            "stage": "cancelled"
                        }),
                    );
                }
                Err("已取消更新下载并清理临时文件".into())
            }
            Err(e) => {
                let msg = e.to_string();
                {
                    let mut g = self.inner.lock().or_recover();
                    g.download_state = "error".to_owned();
                    g.progress = None;
                    g.staged_path = None;
                    g.staged_version = None;
                    g.last_error = Some(msg.clone());
                }
                if let Some(ref emit) = emitter {
                    emit(
                        "app-update-progress",
                        json!({
                            "downloadedBytes": 0,
                            "totalBytes": null,
                            "speedBytesPerSec": 0,
                            "percent": 0,
                            "stage": "error",
                            "error": msg
                        }),
                    );
                }
                Err(msg.into())
            }
        }
    }
}
