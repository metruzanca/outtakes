use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use chrono::{Local, Utc};
use outtakes_core::{
    ClipMeta, ClipView, Config, DAEMON_BUS_NAME, Host, MediaInfo, S3Uploader, Secrets, ShareRecord,
    VERSION, VersionInfo, active_path, add_version, cache_dir, clip_view_for,
    current_source_signature, delete_clip_chain, detect_single_game, ensure_thumbnail,
    finalize_clip, list_clip_views, load_clip, load_config, load_secrets, migrate_legacy_cache,
    new_clip_stem, next_version_file, probe_media, restore_version, save_config, save_secrets,
    share_copy_path, thumb_path, track_names, trim_exact, update_meta, valid_share_preset,
    verify_tools, wait_for_finalized_file, write_meta,
};
use outtakes_platform::audio::{list_app_streams, list_audio_devices};
use outtakes_platform::autostart::set_autostart;
use outtakes_platform::desktop::reveal_directory;
use outtakes_platform::host::FlatpakHost;
use outtakes_platform::sound::play_chime;
use outtakes_platform::tray::{HotkeyWatcher, OuttakesTray, PressCallback, TrayAction};
use outtakes_rpc::{AudioDevice, SettingsUpdate, SettingsView, Status};
use tokio::sync::{Mutex as AsyncMutex, RwLock, watch};
use tokio::task::JoinHandle;

use crate::recorder::GSRProcess;

type LogFn = Arc<dyn Fn(String) + Send + Sync>;

#[derive(Debug)]
struct StateFlags {
    saving: usize,
    last_clip_id: String,
    last_clip_error: String,
    tray_up: bool,
}

pub struct Daemon {
    logf: LogFn,
    host: Arc<dyn Host>,
    cfg: RwLock<Config>,
    secrets: RwLock<Secrets>,
    dirs: RwLock<(PathBuf, PathBuf)>,
    rec: AsyncMutex<Option<Arc<GSRProcess>>>,
    rec_err: StdMutex<String>,
    rec_restart_tx: watch::Sender<u64>,
    state: StdMutex<StateFlags>,
    op_lock: AsyncMutex<()>,
    save_lock: AsyncMutex<()>,
    save_counter: AtomicU64,
    reserved_stems: StdMutex<HashSet<String>>,
    hotkey: AsyncMutex<Option<HotkeyWatcher>>,
    share_jobs: StdMutex<HashSet<String>>,
    shutdown_tx: watch::Sender<bool>,
    handle: tokio::runtime::Handle,
    jobs: StdMutex<Vec<JoinHandle<()>>>,
}

impl Daemon {
    pub async fn new(logf: LogFn) -> Result<Arc<Self>, String> {
        let mut cfg = load_config().unwrap_or_else(|err| {
            logf(format!("config: {err}; using defaults"));
            let mut cfg = Config::default_config();
            cfg.normalize();
            cfg
        });
        cfg.normalize();
        let secrets = load_secrets().unwrap_or_else(|err| {
            logf(format!("secrets: {err}"));
            Secrets::default()
        });
        let clips_dir = PathBuf::from(&cfg.output.directory);
        let cache = cache_dir().unwrap_or_else(|_| clips_dir.join(".cache"));
        for dir in [
            clips_dir.clone(),
            cache.clone(),
            clips_dir.join(".outtakes").join("gsr"),
        ] {
            if let Err(err) = std::fs::create_dir_all(&dir) {
                return Err(format!("create {}: {err}", dir.display()));
            }
        }
        if let Err(err) = migrate_legacy_cache(&cache) {
            logf(format!("cache migration: {err}"));
        }
        let (rec_restart_tx, _) = watch::channel(0u64);
        let (shutdown_tx, _) = watch::channel(false);
        Ok(Arc::new(Self {
            logf,
            host: Arc::new(FlatpakHost),
            cfg: RwLock::new(cfg),
            secrets: RwLock::new(secrets),
            dirs: RwLock::new((clips_dir, cache)),
            rec: AsyncMutex::new(None),
            rec_err: StdMutex::new(String::new()),
            rec_restart_tx,
            state: StdMutex::new(StateFlags {
                saving: 0,
                last_clip_id: String::new(),
                last_clip_error: String::new(),
                tray_up: false,
            }),
            op_lock: AsyncMutex::new(()),
            save_lock: AsyncMutex::new(()),
            save_counter: AtomicU64::new(0),
            reserved_stems: StdMutex::new(HashSet::new()),
            hotkey: AsyncMutex::new(None),
            share_jobs: StdMutex::new(HashSet::new()),
            shutdown_tx,
            handle: tokio::runtime::Handle::current(),
            jobs: StdMutex::new(Vec::new()),
        }))
    }

    pub fn log(&self, msg: impl Into<String>) {
        (self.logf)(msg.into());
    }

    pub async fn config(&self) -> Config {
        self.cfg.read().await.clone()
    }

    pub async fn secrets(&self) -> Secrets {
        self.secrets.read().await.clone()
    }

    pub async fn dirs(&self) -> (PathBuf, PathBuf) {
        self.dirs.read().await.clone()
    }

    pub fn host(&self) -> Arc<dyn Host> {
        Arc::clone(&self.host)
    }

    pub fn shutdown_receiver(&self) -> watch::Receiver<bool> {
        self.shutdown_tx.subscribe()
    }

    pub fn request_quit(&self) {
        let _ = self.shutdown_tx.send(true);
    }

    pub fn set_tray_up(&self, up: bool) {
        if let Ok(mut state) = self.state.lock() {
            state.tray_up = up;
        }
    }

    fn set_last_clip_error(&self, msg: impl Into<String>) {
        let msg = msg.into();
        if !msg.is_empty() {
            self.log(msg.clone());
        }
        if let Ok(mut state) = self.state.lock() {
            state.last_clip_error = msg;
        }
    }

    pub async fn status(&self) -> Status {
        let rec_present = self.rec.lock().await.is_some();
        let rec_err = self.rec_err.lock().map(|s| s.clone()).unwrap_or_default();
        let (saving_count, last_id, last_err, tray_up) = self
            .state
            .lock()
            .map(|s| {
                (
                    s.saving,
                    s.last_clip_id.clone(),
                    s.last_clip_error.clone(),
                    s.tray_up,
                )
            })
            .unwrap_or_default();
        let saving = saving_count > 0;
        let cfg = self.config().await;
        let (clips_dir, _) = self.dirs().await;
        let healthy = rec_present && rec_err.is_empty();
        Status {
            healthy,
            recording: healthy,
            saving,
            error: rec_err,
            last_clip_id: last_id,
            last_clip_error: last_err,
            clip_dir: clips_dir.to_string_lossy().into_owned(),
            hotkey: cfg.hotkey.key,
            tray: tray_up,
            version: VERSION.to_string(),
        }
    }

    async fn set_recorder(&self, rec: Option<Arc<GSRProcess>>, err: String) {
        *self.rec.lock().await = rec;
        if let Ok(mut slot) = self.rec_err.lock() {
            *slot = err;
        }
    }

    fn signal_recorder_restart(&self) {
        let next = *self.rec_restart_tx.borrow() + 1;
        let _ = self.rec_restart_tx.send(next);
    }

    pub fn trigger_clip(self: &Arc<Self>) {
        {
            let Ok(mut state) = self.state.lock() else {
                return;
            };
            state.saving = state.saving.saturating_add(1);
            state.last_clip_error.clear();
        }
        let d = Arc::clone(self);
        let handle = self.handle.spawn(async move {
            d.save_clip_job(Local::now()).await;
        });
        if let Ok(mut jobs) = self.jobs.lock() {
            jobs.push(handle);
        }
    }

    fn reserve_clip_stem(
        &self,
        clips_dir: &Path,
        now: chrono::DateTime<Local>,
        game: &str,
    ) -> String {
        let base = new_clip_stem(clips_dir, now, game);
        let Ok(mut reserved) = self.reserved_stems.lock() else {
            return base;
        };
        let mut stem = base.clone();
        let mut n = 2;
        while reserved.contains(&stem)
            || clips_dir.join(format!("{stem}.mp4")).exists()
            || clips_dir.join(format!("{stem}.json")).exists()
        {
            stem = format!("{base}_{n}");
            n += 1;
        }
        reserved.insert(stem.clone());
        stem
    }

    async fn save_clip_job(self: &Arc<Self>, now: chrono::DateTime<Local>) {
        struct SavingReset(Arc<Daemon>);
        impl Drop for SavingReset {
            fn drop(&mut self) {
                if let Ok(mut state) = self.0.state.lock() {
                    state.saving = state.saving.saturating_sub(1);
                }
            }
        }
        let _reset = SavingReset(Arc::clone(self));
        let cfg = self.config().await;
        let (clips_dir, cache) = self.dirs().await;
        if self.rec.lock().await.is_none() {
            self.set_last_clip_error("The recorder is not running. Check the daemon error.");
            return;
        }
        let game = match detect_single_game(self.host.as_ref(), &cfg.games.custom).await {
            Ok(game) => game,
            Err(err) => {
                self.log(format!("game tag detection: {err}"));
                String::new()
            }
        };
        // GSR only accepts one save-replay request at a time. Serialize just
        // that request so queued saves start the moment GSR finishes writing
        // the previous raw file, while finalization runs concurrently.
        let raw = {
            let _save_guard = self.save_lock.lock().await;
            let rec = self.rec.lock().await.clone();
            let Some(rec) = rec else {
                self.set_last_clip_error("The recorder is not running. Check the daemon error.");
                return;
            };
            let saved = match rec.save_clip(cfg.recording.clip_seconds).await {
                Ok(path) => path,
                Err(err) => {
                    self.set_last_clip_error(format!("Could not save clip: {err}"));
                    return;
                }
            };
            // GSR names replay files by the second. Move each raw file out of
            // the way before releasing the save lock so a back-to-back save
            // in the same second cannot overwrite it while finalizing.
            let id = self.save_counter.fetch_add(1, Ordering::Relaxed);
            let dir = saved
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| clips_dir.join(".outtakes").join("gsr"));
            let isolated = dir.join(format!(".clip-pending-{}-{id}.mp4", std::process::id()));
            if let Err(err) = std::fs::rename(&saved, &isolated) {
                self.set_last_clip_error(format!("Could not isolate saved clip: {err}"));
                return;
            }
            isolated
        };
        {
            let host = Arc::clone(&self.host);
            let cfg = cfg.clone();
            let cache = cache.clone();
            let logf = Arc::clone(&self.logf);
            tokio::spawn(async move {
                play_chime(host.as_ref(), &cfg, &cache, |msg| logf(msg)).await;
            });
        }
        if let Err(err) =
            wait_for_finalized_file(self.host.as_ref(), &raw, Duration::ZERO, Duration::ZERO).await
        {
            self.set_last_clip_error(format!("The saved clip is unreadable: {err}"));
            return;
        }
        let stem = self.reserve_clip_stem(&clips_dir, now, &game);
        let final_name = format!("{stem}.mp4");
        let final_path = clips_dir.join(&final_name);
        let info = match finalize_clip(
            self.host.as_ref(),
            &raw,
            &final_path,
            &track_names(&cfg.audio),
            cfg.recording.clip_seconds as f64,
        )
        .await
        {
            Ok(info) => info,
            Err(err) => {
                self.set_last_clip_error(format!("Could not finalize clip: {err}"));
                return;
            }
        };
        let _ = std::fs::remove_file(&raw);
        let thumb = thumb_path(&cache, &final_name);
        if let Err(err) = ensure_thumbnail(self.host.as_ref(), &final_path, &thumb).await {
            self.log(format!("thumbnail: {err}"));
        }
        let created = now
            .with_timezone(&Utc)
            .format("%Y-%m-%dT%H:%M:%SZ")
            .to_string();
        let title = if game.trim().is_empty() {
            format!("Outtakes {}", now.format("%Y-%m-%d %H:%M:%S"))
        } else {
            game.clone()
        };
        let meta = ClipMeta {
            schema_version: 1,
            id: stem.clone(),
            created_at: created.clone(),
            active_file: final_name.clone(),
            title,
            game,
            tags: Vec::new(),
            duration: info.duration,
            width: info.width,
            height: info.height,
            tracks: info.tracks.clone(),
            versions: vec![VersionInfo {
                file: final_name.clone(),
                created_at: created,
                kind: "original".to_string(),
                duration: info.duration,
                width: info.width,
                height: info.height,
                tracks: info.tracks,
            }],
            shares: BTreeMap::new(),
        };
        if let Err(err) = write_meta(&clips_dir, meta) {
            self.set_last_clip_error(format!("Could not write clip metadata: {err}"));
            return;
        }
        if let Ok(mut state) = self.state.lock() {
            state.last_clip_id = stem;
            state.last_clip_error.clear();
        }
        self.log(format!("clip saved: {final_name} ({:.1}s)", info.duration));
    }

    pub async fn settings(&self) -> SettingsView {
        let cfg = self.config().await;
        let sec = self.secrets().await;
        let audio_devices: Vec<AudioDevice> = list_audio_devices(self.host.as_ref())
            .await
            .into_iter()
            .map(|d| AudioDevice {
                name: d.name,
                description: d.description,
            })
            .collect();
        let app_streams = list_app_streams(self.host.as_ref()).await;
        SettingsView {
            config: cfg,
            s3_access_key: sec.s3_access_key,
            s3_secret_key: sec.s3_secret_key,
            audio_devices,
            app_streams,
        }
    }

    pub async fn apply_settings(self: &Arc<Self>, update: SettingsUpdate) -> Result<(), String> {
        let _guard = self.op_lock.lock().await;
        let mut new_cfg = update.config.clone();
        new_cfg.normalize();
        let old_cfg = self.config().await;
        let old_secrets = self.secrets().await;
        let mut new_secrets = old_secrets.clone();
        if let Some(key) = update.s3_access_key {
            new_secrets.s3_access_key = key;
        }
        if let Some(key) = update.s3_secret_key {
            new_secrets.s3_secret_key = key;
        }
        if new_cfg.autostart != old_cfg.autostart {
            set_autostart(new_cfg.autostart).map_err(|e| format!("autostart: {e}"))?;
        }
        save_secrets(&new_secrets)?;
        save_config(&new_cfg)?;
        let clips_dir = PathBuf::from(&new_cfg.output.directory);
        let cache = cache_dir().unwrap_or_else(|_| clips_dir.join(".cache"));
        for dir in [
            clips_dir.clone(),
            cache.clone(),
            clips_dir.join(".outtakes").join("gsr"),
        ] {
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        }
        *self.cfg.write().await = new_cfg.clone();
        *self.secrets.write().await = new_secrets;
        *self.dirs.write().await = (clips_dir, cache);
        if new_cfg.hotkey.key != old_cfg.hotkey.key {
            self.restart_hotkey(&new_cfg.hotkey.key).await?;
        }
        if capture_affecting_changed(&old_cfg, &new_cfg) {
            self.signal_recorder_restart();
        }
        Ok(())
    }

    fn capture_cfg_diff(a: &Config, b: &Config) -> bool {
        a.recording.fps != b.recording.fps
            || a.recording.buffer_seconds != b.recording.buffer_seconds
            || a.recording.display != b.recording.display
            || a.output.directory != b.output.directory
            || a.audio != b.audio
    }

    pub async fn list_clips(&self) -> Result<Vec<ClipView>, String> {
        let (clips_dir, cache) = self.dirs().await;
        list_clip_views(&clips_dir, &cache)
    }

    pub async fn update_clip(
        &self,
        id: &str,
        title: &str,
        game: &str,
        tags_csv: &str,
    ) -> Result<ClipView, String> {
        let _guard = self.op_lock.lock().await;
        let (clips_dir, cache) = self.dirs().await;
        let mut meta = load_clip(&clips_dir, id)?;
        meta.title = title.to_string();
        meta.game = game.to_string();
        meta.tags = outtakes_core::normalize_tags(
            &tags_csv
                .split(',')
                .map(|s| s.to_string())
                .collect::<Vec<_>>(),
        );
        update_meta(&clips_dir, &meta)?;
        Ok(clip_view_for(&clips_dir, &cache, meta))
    }

    pub async fn trim_clip(&self, id: &str, start: f64, end: f64) -> Result<ClipView, String> {
        let _guard = self.op_lock.lock().await;
        let (clips_dir, cache) = self.dirs().await;
        let mut meta = load_clip(&clips_dir, id)?;
        let info = if meta.duration <= 0.0 {
            probe_media(self.host.as_ref(), &active_path(&clips_dir, &meta)).await?
        } else {
            MediaInfo {
                duration: meta.duration,
                tracks: meta.tracks.clone(),
                ..MediaInfo::default()
            }
        };
        let mut start = start.max(0.0);
        let mut end = end;
        if end > info.duration && end - info.duration < 0.05 {
            end = info.duration;
        }
        if end > info.duration {
            return Err(format!(
                "trim end {:.2}s is past clip duration {:.2}s",
                end, info.duration
            ));
        }
        if end - start < outtakes_core::MIN_TRIM_SECONDS {
            return Err(format!(
                "trimmed clip must be at least {:.1} seconds",
                outtakes_core::MIN_TRIM_SECONDS
            ));
        }
        if start < 0.0 {
            start = 0.0;
        }
        let next_file = next_version_file(&clips_dir, &meta.id);
        let next_path = clips_dir.join(&next_file);
        let new_info = match trim_exact(
            self.host.as_ref(),
            &active_path(&clips_dir, &meta),
            &next_path,
            start,
            end,
            &info,
        )
        .await
        {
            Ok(info) => info,
            Err(err) => {
                let _ = std::fs::remove_file(&next_path);
                return Err(err);
            }
        };
        add_version(
            &clips_dir,
            &mut meta,
            &next_file,
            "trim",
            Utc::now(),
            &new_info,
        )?;
        if let Err(err) = ensure_thumbnail(
            self.host.as_ref(),
            &next_path,
            &thumb_path(&cache, &next_file),
        )
        .await
        {
            self.log(format!("thumbnail: {err}"));
        }
        Ok(clip_view_for(&clips_dir, &cache, meta))
    }

    pub async fn restore_clip_version(&self, id: &str, file: &str) -> Result<ClipView, String> {
        let _guard = self.op_lock.lock().await;
        let (clips_dir, cache) = self.dirs().await;
        let mut meta = load_clip(&clips_dir, id)?;
        restore_version(&clips_dir, &mut meta, file)?;
        if let Err(err) = ensure_thumbnail(
            self.host.as_ref(),
            &active_path(&clips_dir, &meta),
            &thumb_path(&cache, &meta.active_file),
        )
        .await
        {
            self.log(format!("thumbnail: {err}"));
        }
        Ok(clip_view_for(&clips_dir, &cache, meta))
    }

    pub async fn delete_clip(&self, id: &str) -> Result<(), String> {
        let _guard = self.op_lock.lock().await;
        let (clips_dir, cache) = self.dirs().await;
        delete_clip_chain(&clips_dir, &cache, id)?;
        if let Ok(mut state) = self.state.lock() {
            if state.last_clip_id == id {
                state.last_clip_id.clear();
            }
        }
        Ok(())
    }

    pub async fn reveal_clip(&self, id: &str) -> Result<(), String> {
        let (clips_dir, _) = self.dirs().await;
        let meta = load_clip(&clips_dir, id)?;
        let dir = active_path(&clips_dir, &meta)
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or(clips_dir);
        reveal_directory(self.host.as_ref(), &dir)
    }

    pub async fn share_clip(self: &Arc<Self>, id: &str, preset: &str) -> Result<(), String> {
        if !valid_share_preset(preset) {
            return Err(format!("unknown share preset {preset:?}"));
        }
        let (clips_dir, _) = self.dirs().await;
        {
            let _guard = self.op_lock.lock().await;
            load_clip(&clips_dir, id)?;
        }
        let cfg = self.config().await;
        let sec = self.secrets().await;
        S3Uploader::new(&cfg.share.s3, &sec)?;
        let key = format!("{id}|{preset}");
        {
            let Ok(mut jobs) = self.share_jobs.lock() else {
                return Err("share job lock poisoned".to_string());
            };
            if !jobs.insert(key.clone()) {
                return Ok(());
            }
        }
        let d = Arc::clone(self);
        let preset = preset.to_string();
        let id = id.to_string();
        let handle = self.handle.spawn(async move {
            d.share_job(&id, &preset).await;
            if let Ok(mut jobs) = d.share_jobs.lock() {
                jobs.remove(&format!("{id}|{preset}"));
            }
        });
        if let Ok(mut jobs) = self.jobs.lock() {
            jobs.push(handle);
        }
        Ok(())
    }

    async fn update_share(
        &self,
        id: &str,
        preset: &str,
        mutate: impl FnOnce(&mut ClipMeta, &mut ShareRecord),
    ) -> Result<(), String> {
        let _guard = self.op_lock.lock().await;
        let (clips_dir, _) = self.dirs().await;
        let mut meta = load_clip(&clips_dir, id)?;
        let mut rec = meta.shares.get(preset).cloned().unwrap_or_default();
        rec.preset = preset.to_string();
        mutate(&mut meta, &mut rec);
        meta.shares.insert(preset.to_string(), rec);
        write_meta(&clips_dir, meta)
    }

    async fn share_job(self: &Arc<Self>, id: &str, preset: &str) {
        let cfg = self.config().await;
        let sec = self.secrets().await;
        let (clips_dir, _) = self.dirs().await;
        let meta = {
            let _guard = self.op_lock.lock().await;
            match load_clip(&clips_dir, id) {
                Ok(meta) => meta,
                Err(err) => {
                    self.log(format!("share {id}: {err}"));
                    return;
                }
            }
        };
        let uploader = match S3Uploader::new(&cfg.share.s3, &sec) {
            Ok(uploader) => uploader,
            Err(err) => {
                let _ = self
                    .update_share(id, preset, |_, r| {
                        r.status = "error".to_string();
                        r.error = err.clone();
                    })
                    .await;
                return;
            }
        };
        let key = uploader.object_key(&meta.active_file, preset);
        let expected_url = uploader.public_url(&key);
        let rec = meta.shares.get(preset).cloned().unwrap_or_default();
        let valid_copy = share_copy_current(&clips_dir, &meta, &rec);
        if rec.status == "done" && !rec.url.is_empty() && valid_copy && rec.url == expected_url {
            return;
        }
        let mut effective_rec = rec.clone();
        if !valid_copy {
            let share_path = share_copy_path(&clips_dir, id, preset);
            if let Err(err) = self
                .update_share(id, preset, |_, r| {
                    r.status = "encoding".to_string();
                    r.error.clear();
                    r.url.clear();
                    r.uploaded_at.clear();
                })
                .await
            {
                self.log(format!("share {id}/{preset}: {err}"));
                return;
            }
            if let Err(err) = outtakes_core::encode_share(
                self.host.as_ref(),
                &active_path(&clips_dir, &meta),
                &share_path,
                preset,
            )
            .await
            {
                let _ = self
                    .update_share(id, preset, |_, r| {
                        r.status = "error".to_string();
                        r.error = format!("encode: {err}");
                    })
                    .await;
                return;
            }
            let (size, mtime) = match current_source_signature(&clips_dir, &meta) {
                Ok(v) => v,
                Err(err) => {
                    let _ = self
                        .update_share(id, preset, |_, r| {
                            r.status = "error".to_string();
                            r.error = err.clone();
                        })
                        .await;
                    return;
                }
            };
            let rel_path = share_path
                .strip_prefix(&clips_dir)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|_| share_path.to_string_lossy().into_owned());
            if let Err(err) = self
                .update_share(id, preset, |_, r| {
                    r.path = rel_path.clone();
                    r.source_file = meta.active_file.clone();
                    r.source_size = size;
                    r.source_mtime = mtime;
                    r.status = "uploading".to_string();
                    r.error.clear();
                })
                .await
            {
                self.log(format!("share {id}/{preset}: {err}"));
                return;
            }
            effective_rec.path = rel_path;
        } else if let Err(err) = self
            .update_share(id, preset, |_, r| {
                r.status = "uploading".to_string();
                r.error.clear();
                r.url.clear();
                r.uploaded_at.clear();
            })
            .await
        {
            self.log(format!("share {id}/{preset}: {err}"));
            return;
        }
        let share_abs = clips_dir.join(&effective_rec.path);
        match uploader.put_file(&share_abs, &key).await {
            Ok(url) => {
                let _ = self
                    .update_share(id, preset, |_, r| {
                        r.status = "done".to_string();
                        r.url = url.clone();
                        r.error.clear();
                        r.uploaded_at = Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
                    })
                    .await;
                self.log(format!("shared {id} ({preset}): {url}"));
            }
            Err(err) => {
                let _ = self
                    .update_share(id, preset, |_, r| {
                        r.status = "error".to_string();
                        r.error = err.clone();
                    })
                    .await;
                self.log(format!("share {id}/{preset} failed: {err}"));
            }
        }
    }

    async fn restart_hotkey(self: &Arc<Self>, key_name: &str) -> Result<(), String> {
        let mut slot = self.hotkey.lock().await;
        if let Some(mut watcher) = slot.take() {
            watcher.stop();
        }
        let d = Arc::clone(self);
        let on_press: PressCallback = Arc::new(move || {
            d.trigger_clip();
        });
        let logf = Arc::clone(&self.logf);
        let logf: Arc<dyn Fn(String) + Send + Sync> = Arc::new(move |msg| logf(msg));
        match HotkeyWatcher::new(key_name, on_press, logf) {
            Ok(mut watcher) => {
                watcher.start();
                *slot = Some(watcher);
                Ok(())
            }
            Err(err) => Err(format!("hotkey: {err}")),
        }
    }

    async fn recorder_loop(self: &Arc<Self>) {
        let mut backoff = Duration::from_secs(2);
        let mut restart_rx = self.rec_restart_tx.subscribe();
        restart_rx.borrow_and_update();
        loop {
            if *self.shutdown_tx.borrow() {
                return;
            }
            let cfg = self.config().await;
            match GSRProcess::start(Arc::clone(&self.host), &cfg, Arc::clone(&self.logf)).await {
                Ok(rec) => {
                    backoff = Duration::from_secs(2);
                    let pid = rec.pid();
                    self.set_recorder(Some(Arc::clone(&rec)), String::new())
                        .await;
                    self.log(format!("recorder started (pid={pid})"));
                    let mut done = rec.done_receiver();
                    let mut shutdown = self.shutdown_tx.subscribe();
                    tokio::select! {
                        _ = async { let _ = done.wait_for(|v| *v).await; } => {
                            let detail = rec.last_output();
                            let mut msg = "gpu-screen-recorder exited unexpectedly".to_string();
                            if !detail.is_empty() {
                                msg.push_str(": ");
                                msg.push_str(&detail);
                            }
                            self.set_recorder(None, msg.clone()).await;
                            self.log(format!("recorder exited: {msg}"));
                            tokio::time::sleep(Duration::from_secs(2)).await;
                        }
                        _ = async { let _ = shutdown.wait_for(|v| *v).await; } => {
                            rec.stop().await;
                            return;
                        }
                        _ = restart_rx.changed() => {
                            self.set_recorder(None, "restarting gpu-screen-recorder".to_string()).await;
                            rec.stop().await;
                            self.set_recorder(None, String::new()).await;
                        }
                    }
                }
                Err(err) => {
                    self.set_recorder(None, err.clone()).await;
                    self.log(format!("recorder start failed: {err}"));
                    tokio::time::sleep(backoff).await;
                    backoff = (backoff * 2).min(Duration::from_secs(30));
                }
            }
        }
    }

    async fn hotkey_loop(self: &Arc<Self>) {
        // Initial startup only, restarts are handled inline by ApplySettings.
        let key = self.config().await.hotkey.key;
        if let Err(err) = self.restart_hotkey(&key).await {
            self.log(err);
        }
    }

    pub async fn run(self: &Arc<Self>) -> Result<(), String> {
        if let Err(err) = verify_tools(self.host.as_ref()).await {
            self.log(format!("startup check: {err}"));
        }
        let conn = zbus::connection::Builder::session()
            .map_err(|e| e.to_string())?
            .name(DAEMON_BUS_NAME)
            .map_err(|e| format!("own {DAEMON_BUS_NAME}: {e}"))?
            .serve_at(
                outtakes_core::DAEMON_PATH,
                crate::service::DaemonService {
                    daemon: Arc::clone(self),
                },
            )
            .map_err(|e| e.to_string())?
            .build()
            .await
            .map_err(|e| format!("export daemon: {e}"))?;

        self.start_tray_thread();
        tokio::spawn({
            let d = Arc::clone(self);
            async move { d.recorder_loop().await }
        });
        self.hotkey_loop().await;

        let mut shutdown = self.shutdown_tx.subscribe();
        #[cfg(unix)]
        {
            use tokio::signal::unix::{SignalKind, signal};
            let d = Arc::clone(self);
            let mut term = signal(SignalKind::terminate()).map_err(|e| e.to_string())?;
            tokio::spawn(async move {
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {}
                    _ = term.recv() => {}
                }
                d.request_quit();
            });
        }
        #[cfg(not(unix))]
        {
            let d = Arc::clone(self);
            tokio::spawn(async move {
                let _ = tokio::signal::ctrl_c().await;
                d.request_quit();
            });
        }
        let _ = shutdown.wait_for(|v| *v).await;
        self.cleanup().await;
        drop(conn);
        Ok(())
    }

    async fn cleanup(&self) {
        if let Some(mut watcher) = self.hotkey.lock().await.take() {
            watcher.stop();
        }
        let rec = self.rec.lock().await.take();
        if let Some(rec) = rec {
            rec.stop().await;
        }
    }

    fn start_tray_thread(self: &Arc<Self>) {
        let d = Arc::clone(self);
        let shutdown = self.shutdown_tx.subscribe();
        std::thread::spawn(move || {
            let mut tray: Option<OuttakesTray> = None;
            let mut retry_at = std::time::Instant::now();
            loop {
                if *shutdown.borrow() {
                    return;
                }
                if tray.is_none() && std::time::Instant::now() >= retry_at {
                    match OuttakesTray::spawn(|| {}) {
                        Some(t) => {
                            d.set_tray_up(t.is_shown());
                            d.log("tray icon registered");
                            tray = Some(t);
                        }
                        None => {
                            d.set_tray_up(false);
                            retry_at = std::time::Instant::now() + Duration::from_secs(10);
                        }
                    }
                }
                if let Some(t) = tray.as_mut() {
                    let shown = t.is_shown();
                    d.set_tray_up(shown);
                    for action in t.events() {
                        match action {
                            TrayAction::Open => spawn_ui(&d.logf),
                            TrayAction::Save => d.trigger_clip(),
                            TrayAction::Quit => d.request_quit(),
                        }
                    }
                    let status = d.handle.block_on(d.status());
                    let detail = if !status.error.is_empty() {
                        format!("Recorder error: {}", status.error)
                    } else if status.saving {
                        "Saving clip...".to_string()
                    } else if status.healthy {
                        "Recording (buffer ready)".to_string()
                    } else {
                        "Starting recorder...".to_string()
                    };
                    let detail: String = detail.chars().take(120).collect();
                    t.set_state(status.healthy, status.saving, &detail);
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        });
    }
}

fn capture_affecting_changed(a: &Config, b: &Config) -> bool {
    Daemon::capture_cfg_diff(a, b)
}

fn share_copy_current(clips_dir: &Path, meta: &ClipMeta, rec: &ShareRecord) -> bool {
    if rec.path.is_empty() || rec.source_file != meta.active_file {
        return false;
    }
    let share_abs = clips_dir.join(&rec.path);
    match std::fs::metadata(&share_abs) {
        Ok(st) if st.len() > 0 => {}
        _ => return false,
    }
    let Ok((size, mtime)) = current_source_signature(clips_dir, meta) else {
        return false;
    };
    rec.source_size == size && rec.source_mtime == mtime
}

fn spawn_ui(logf: &LogFn) {
    let bin = outtakes_core::ui_binary_path();
    match std::process::Command::new(&bin).spawn() {
        Ok(_) => {}
        Err(err) => logf(format!("launch ui: {err}")),
    }
}
