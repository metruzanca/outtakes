use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui::{self, Color32, RichText};
use fastframe_ui::{AlertDialog, AlertDialogAction, Button, GroupBox, Input, Toggle};
use outtakes_core::{
    ClipMeta, ClipView, Config, MIN_TRIM_SECONDS, SHARE_PRESETS, VersionInfo,
    format_custom_games_inline, format_extra_tracks_inline, format_timestamp,
    parse_custom_games_inline, parse_extra_tracks_inline, parse_timestamp, trim_range,
};
use outtakes_player::Player;
use outtakes_rpc::{AudioDevice, SettingsUpdate, SettingsView, Status};

use crate::icons::Icons;
use crate::timeline::{TimelineState, show as timeline_show};
use crate::worker::{ClientCommand, UiEvent, Worker, spawn_worker};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Clips,
    Settings,
}

pub struct OuttakesApp {
    worker: Option<Worker>,
    events: std::sync::mpsc::Receiver<UiEvent>,
    page: Page,
    show_requested: Arc<AtomicBool>,

    status: Option<Status>,
    status_error: Option<String>,
    tray_up: bool,
    clips: Vec<ClipView>,
    selected_id: String,
    loaded_key: String,
    search: String,
    last_clip_id: String,
    last_clip_error: String,

    // Detail form
    title_input: String,
    game_input: String,
    tags_input: String,
    editing_title: bool,
    focus_title: bool,
    trim_start_field: String,
    trim_end_field: String,
    trim_duration: f64,
    trim_start: f64,
    trim_end: f64,
    trim_syncing: bool,
    trim_timeline: TimelineState,
    version_choices: Vec<VersionInfo>,
    version_idx: usize,
    share_preset_idx: usize,
    message: String,
    error: String,
    confirm_delete: bool,
    trimming: bool,

    // Media
    player: Option<Player>,
    video_texture: Option<egui::TextureHandle>,
    video_size: Option<[usize; 2]>,
    video_playing: bool,
    video_error: Option<String>,
    video_needs_frame: bool,

    thumb_cache: HashMap<String, egui::TextureHandle>,
    thumb_failed: HashSet<String>,

    // Settings form
    settings_loaded: bool,
    settings_base: Option<Config>,
    fps: String,
    buffer_seconds: String,
    clip_seconds: String,
    output_dir: String,
    hotkey: String,
    autostart: bool,
    sound_enabled: bool,
    sound_volume: String,
    mic_enabled: bool,
    mic_device: String,
    game_enabled: bool,
    exclusions: String,
    discord_enabled: bool,
    discord_app: String,
    extras: String,
    custom_games: String,
    s3_endpoint: String,
    s3_region: String,
    s3_bucket: String,
    s3_prefix: String,
    s3_public: String,
    s3_path_style: bool,
    s3_access: String,
    s3_secret: String,
    audio_devices: Vec<AudioDevice>,
    app_streams: Vec<String>,
    settings_message: String,
    settings_error: String,
    settings_saving: bool,
}

impl OuttakesApp {
    pub fn new(
        ctx: &egui::Context,
        show_requested: Arc<AtomicBool>,
        ctx_slot: Arc<Mutex<Option<egui::Context>>>,
    ) -> Self {
        if let Ok(mut slot) = ctx_slot.lock() {
            *slot = Some(ctx.clone());
        }
        let (worker, events) = spawn_worker(ctx.clone(), None);
        Self {
            worker: Some(worker),
            events,
            page: Page::Clips,
            show_requested,
            status: None,
            status_error: None,
            tray_up: true,
            clips: Vec::new(),
            selected_id: String::new(),
            loaded_key: String::new(),
            search: String::new(),
            last_clip_id: String::new(),
            last_clip_error: String::new(),
            title_input: String::new(),
            game_input: String::new(),
            tags_input: String::new(),
            editing_title: false,
            focus_title: false,
            trim_start_field: String::new(),
            trim_end_field: String::new(),
            trim_duration: 0.0,
            trim_start: 0.0,
            trim_end: 0.0,
            trim_syncing: false,
            trim_timeline: TimelineState::default(),
            version_choices: Vec::new(),
            version_idx: 0,
            share_preset_idx: 0,
            message: String::new(),
            error: String::new(),
            confirm_delete: false,
            trimming: false,
            player: None,
            video_texture: None,
            video_size: None,
            video_playing: false,
            video_error: None,
            video_needs_frame: false,
            thumb_cache: HashMap::new(),
            thumb_failed: HashSet::new(),
            settings_loaded: false,
            settings_base: None,
            fps: String::new(),
            buffer_seconds: String::new(),
            clip_seconds: String::new(),
            output_dir: String::new(),
            hotkey: String::new(),
            autostart: false,
            sound_enabled: true,
            sound_volume: String::new(),
            mic_enabled: true,
            mic_device: String::new(),
            game_enabled: true,
            exclusions: String::new(),
            discord_enabled: true,
            discord_app: String::new(),
            extras: String::new(),
            custom_games: String::new(),
            s3_endpoint: String::new(),
            s3_region: String::new(),
            s3_bucket: String::new(),
            s3_prefix: String::new(),
            s3_public: String::new(),
            s3_path_style: true,
            s3_access: String::new(),
            s3_secret: String::new(),
            audio_devices: Vec::new(),
            app_streams: Vec::new(),
            settings_message: String::new(),
            settings_error: String::new(),
            settings_saving: false,
        }
    }

    fn send(&self, cmd: ClientCommand) {
        if let Some(worker) = &self.worker {
            worker.send(cmd);
        }
    }

    fn set_message(&mut self, msg: impl Into<String>) {
        self.message = msg.into();
        self.error.clear();
    }

    fn set_error(&mut self, msg: impl Into<String>) {
        let msg = msg.into();
        eprintln!("clip ui: {msg}");
        self.error = msg;
    }

    fn handle_events(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                UiEvent::Connection(result) => match result {
                    Ok(status) => {
                        self.status_error = None;
                        self.apply_status(status);
                    }
                    Err(err) => {
                        self.status_error = Some(err);
                    }
                },
                UiEvent::Tick(status, clips) => {
                    match status {
                        Ok(st) => {
                            self.status_error = None;
                            self.apply_status(st);
                        }
                        Err(err) => {
                            self.status_error = Some(err);
                        }
                    }
                    match clips {
                        Ok(views) => self.apply_clips(ctx, views),
                        Err(err) => {
                            if self.status_error.is_none() {
                                self.status_error = Some(err);
                            }
                        }
                    }
                }
                UiEvent::Updated { label, result } => {
                    self.trimming = false;
                    match result {
                        Ok(view) => {
                            let id = view.meta.id.clone();
                            if let Some(existing) = self.clips.iter_mut().find(|c| c.meta.id == id)
                            {
                                *existing = view.clone();
                            } else {
                                self.clips.insert(0, view.clone());
                            }
                            match label {
                                "Save title" => {
                                    self.editing_title = false;
                                    self.focus_title = false;
                                    self.title_input = view.meta.title.clone();
                                    self.set_message("Title saved");
                                }
                                "Save details" => {
                                    self.title_input = view.meta.title.clone();
                                    self.game_input = view.meta.game.clone();
                                    self.tags_input = view.meta.tags.join(", ");
                                    self.set_message("Details saved");
                                }
                                _ => {
                                    self.set_message(format!("{label} complete"));
                                    self.selected_id = id;
                                    self.load_detail(ctx, view);
                                }
                            }
                        }
                        Err(err) => self.set_error(format!("{label}: {err}")),
                    }
                }
                UiEvent::Simple { label, result } => match result {
                    Ok(()) => {
                        if label == "Save clip" {
                            self.set_message("Saving clip...");
                        } else if label == "Share" {
                            self.set_message("Sharing clip...");
                        } else if label == "Delete" {
                            self.selected_id.clear();
                            self.clear_detail();
                            self.set_message("Clip deleted");
                        } else if label == "Open folder" {
                            self.set_message("Opened clip folder");
                        } else {
                            self.set_message(format!("{label} complete"));
                        }
                    }
                    Err(err) => self.set_error(format!("{label}: {err}")),
                },
                UiEvent::Settings(result) => match result {
                    Ok(view) => {
                        self.settings_loaded = true;
                        self.apply_settings_view(view);
                    }
                    Err(err) => self.settings_error = format!("Could not read settings: {err}"),
                },
                UiEvent::SettingsSaved(result) => {
                    self.settings_saving = false;
                    match result {
                        Ok(()) => {
                            self.settings_error.clear();
                            self.settings_message = "Settings saved".to_string();
                            self.send(ClientCommand::LoadSettings);
                        }
                        Err(err) => self.settings_error = format!("Save settings: {err}"),
                    }
                }
            }
        }
    }

    fn apply_status(&mut self, st: Status) {
        self.tray_up = st.tray;
        if !st.last_clip_error.is_empty() && st.last_clip_error != self.last_clip_error {
            self.set_error(st.last_clip_error.clone());
        }
        self.last_clip_error = st.last_clip_error.clone();
        self.status = Some(st);
    }

    fn apply_clips(&mut self, ctx: &egui::Context, views: Vec<ClipView>) {
        let last_id_changed = self
            .status
            .as_ref()
            .map(|s| !s.last_clip_id.is_empty() && s.last_clip_id != self.last_clip_id)
            .unwrap_or(false);
        if last_id_changed {
            if let Some(st) = &self.status {
                self.selected_id = st.last_clip_id.clone();
            }
        }
        if let Some(st) = &self.status {
            self.last_clip_id = st.last_clip_id.clone();
        }
        let previous_loaded_key = self.loaded_key.clone();
        let previous_selected = self.selected_id.clone();
        self.clips = views;
        if self.clips.is_empty() {
            if !self.selected_id.is_empty() || !self.loaded_key.is_empty() {
                self.clear_detail();
            }
            return;
        }
        let found = self
            .clips
            .iter()
            .find(|c| c.meta.id == self.selected_id)
            .cloned();
        let found = match found {
            Some(v) => Some(v),
            None => {
                let first = self.clips.first().cloned();
                if let Some(v) = &first {
                    self.selected_id = v.meta.id.clone();
                }
                first
            }
        };
        let Some(view) = found else {
            return;
        };
        let key = format!("{}|{}", view.meta.id, view.meta.active_file);
        if key != previous_loaded_key || self.selected_id != previous_selected {
            self.load_detail(ctx, view);
        }
    }

    fn reset_trim(&mut self, duration: f64) {
        self.trim_syncing = true;
        let duration = if duration < 0.0 { 0.0 } else { duration };
        self.trim_duration = duration;
        self.trim_start = 0.0;
        self.trim_end = duration;
        if duration > 0.0 {
            self.trim_start_field = format_timestamp(0.0);
            self.trim_end_field = format_timestamp(duration);
        } else {
            self.trim_start_field.clear();
            self.trim_end_field.clear();
        }
        self.trim_syncing = false;
    }

    fn set_trim_fields(&mut self) {
        self.trim_syncing = true;
        self.trim_start_field = format_timestamp(self.trim_start);
        self.trim_end_field = format_timestamp(self.trim_end);
        self.trim_syncing = false;
    }

    fn clear_detail(&mut self) {
        if let Some(player) = self.player.as_mut() {
            player.stop();
        }
        self.video_texture = None;
        self.video_size = None;
        self.video_playing = false;
        self.video_needs_frame = false;
        self.video_error = None;
        self.loaded_key.clear();
        self.title_input.clear();
        self.game_input.clear();
        self.tags_input.clear();
        self.reset_trim(0.0);
        self.version_choices.clear();
        self.version_idx = 0;
        self.share_preset_idx = 0;
    }

    fn load_detail(&mut self, ctx: &egui::Context, view: ClipView) {
        self.selected_id = view.meta.id.clone();
        self.loaded_key = format!("{}|{}", view.meta.id, view.meta.active_file);
        self.title_input = view.meta.title.clone();
        self.game_input = view.meta.game.clone();
        self.tags_input = view.meta.tags.join(", ");
        self.editing_title = false;
        self.focus_title = false;
        self.reset_trim(view.meta.duration);
        self.version_choices = view.meta.versions.clone();
        self.version_idx = self
            .version_choices
            .iter()
            .position(|v| v.file == view.meta.active_file)
            .unwrap_or(0);
        let preview_size = preview_dimensions(view.meta.width, view.meta.height);
        self.setup_media(ctx, &view.active_path, preview_size);
    }

    fn setup_media(&mut self, ctx: &egui::Context, path: &str, preview_size: Option<(u32, u32)>) {
        if self.player.is_none() {
            match Player::new() {
                Ok(player) => self.player = Some(player),
                Err(err) => {
                    self.video_error = Some(err);
                    return;
                }
            }
        }
        self.video_texture = None;
        self.video_size = None;
        self.video_playing = false;
        self.video_error = None;
        self.video_needs_frame = false;
        if let Some(player) = self.player.as_mut() {
            player.stop();
            if !path.is_empty() {
                if let Err(err) = player.load(Path::new(path), preview_size) {
                    self.video_error = Some(err);
                } else {
                    self.video_needs_frame = true;
                }
            }
        }
        ctx.request_repaint_after(Duration::from_millis(30));
    }

    fn seek_video(&mut self, seconds: f64) {
        let seconds = if seconds < 0.0 { 0.0 } else { seconds };
        let seconds = if self.trim_duration > 0.0 && seconds > self.trim_duration {
            self.trim_duration
        } else {
            seconds
        };
        if let Some(player) = self.player.as_mut() {
            if let Err(err) = player.seek(seconds) {
                self.set_error(format!("Seek: {err}"));
            } else {
                self.video_needs_frame = true;
            }
        }
    }

    fn start_trim_loop(&mut self) {
        if self.trim_duration < MIN_TRIM_SECONDS || self.trim_end <= self.trim_start {
            return;
        }
        self.seek_video(self.trim_start);
        let mut error = None;
        let mut playing = false;
        if let Some(player) = self.player.as_mut() {
            if !player.is_playing() {
                if let Err(err) = player.play() {
                    error = Some(format!("Playback: {err}"));
                }
            }
            playing = player.is_playing();
        }
        self.video_playing = playing;
        if let Some(err) = error {
            self.set_error(err);
        }
    }

    fn toggle_play(&mut self) {
        let mut error = None;
        let mut playing = false;
        if let Some(player) = self.player.as_mut() {
            let result = if player.is_playing() {
                player.pause()
            } else {
                player.play()
            };
            if let Err(err) = result {
                error = Some(format!("Playback: {err}"));
            }
            playing = player.is_playing();
        }
        self.video_playing = playing;
        if let Some(err) = error {
            self.set_error(err);
        }
    }

    fn update_video(&mut self, ctx: &egui::Context) {
        let Some(player) = self.player.as_mut() else {
            return;
        };
        let mut last_frame = None;
        while let Some(frame) = player.take_frame() {
            last_frame = Some(frame);
        }
        let error = player.error();
        let mut playing = player.is_playing();
        if playing && !ctx.input(|input| input.focused) {
            let _ = player.pause();
            playing = false;
        }
        let eos = player.eos();
        let mut looped = false;
        if playing && self.trim_duration >= MIN_TRIM_SECONDS && self.trim_end > self.trim_start {
            let position = player.position().unwrap_or(0.0);
            let near_end = position >= self.trim_end - 0.015;
            if near_end || eos {
                if player.seek(self.trim_start).is_ok() {
                    if !player.is_playing() {
                        let _ = player.play();
                    }
                    playing = true;
                    looped = true;
                    self.video_needs_frame = true;
                }
            }
        }
        if eos && !looped {
            let _ = player.pause();
            self.video_playing = false;
        } else {
            self.video_playing = playing;
        }
        if let Some(err) = error {
            if self.video_error.as_deref() != Some(err.as_str()) {
                self.video_error = Some(err);
            }
        }
        if let Some(frame) = last_frame {
            self.video_needs_frame = false;
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [frame.width as usize, frame.height as usize],
                &frame.rgba,
            );
            if self.video_texture.is_none()
                || self.video_size != Some([frame.width as usize, frame.height as usize])
            {
                self.video_texture =
                    Some(ctx.load_texture("clip-video", image, egui::TextureOptions::LINEAR));
                self.video_size = Some([frame.width as usize, frame.height as usize]);
            } else if let Some(texture) = &mut self.video_texture {
                texture.set(image, egui::TextureOptions::LINEAR);
            }
        }
        if self.video_playing {
            ctx.request_repaint();
        } else if self.video_needs_frame {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
    }

    fn apply_settings_view(&mut self, view: SettingsView) {
        let cfg = view.config;
        self.fps = cfg.recording.fps.to_string();
        self.buffer_seconds = cfg.recording.buffer_seconds.to_string();
        self.clip_seconds = cfg.recording.clip_seconds.to_string();
        self.output_dir = cfg.output.directory.clone();
        self.hotkey = cfg.hotkey.key.clone();
        self.autostart = cfg.autostart;
        self.sound_enabled = cfg.sound.enabled;
        self.sound_volume = format!("{:.2}", cfg.sound.volume);
        self.mic_enabled = cfg.audio.mic_enabled;
        self.mic_device = cfg.audio.mic_device.clone();
        self.game_enabled = cfg.audio.game_enabled;
        self.exclusions = cfg.audio.exclusions.join(", ");
        self.discord_enabled = cfg.audio.discord_enabled;
        self.discord_app = cfg.audio.discord_app.clone();
        self.extras = format_extra_tracks_inline(&cfg.audio.extra_tracks);
        self.custom_games = format_custom_games_inline(&cfg.games.custom);
        self.s3_endpoint = cfg.share.s3.endpoint.clone();
        self.s3_region = cfg.share.s3.region.clone();
        self.s3_bucket = cfg.share.s3.bucket.clone();
        self.s3_prefix = cfg.share.s3.prefix.clone();
        self.s3_public = cfg.share.s3.public_base_url.clone();
        self.s3_path_style = cfg.share.s3.path_style;
        self.s3_access = view.s3_access_key.clone();
        self.s3_secret = view.s3_secret_key.clone();
        self.audio_devices = view.audio_devices.clone();
        self.app_streams = view.app_streams.clone();
        self.settings_base = Some(cfg);
        self.settings_error.clear();
    }

    fn read_trim_fields(&mut self) -> Result<(f64, f64), String> {
        if self.trim_duration < MIN_TRIM_SECONDS {
            return Err("clip is too short to trim".to_string());
        }
        let start =
            parse_timestamp(&self.trim_start_field).map_err(|e| format!("start timestamp: {e}"))?;
        let end =
            parse_timestamp(&self.trim_end_field).map_err(|e| format!("end timestamp: {e}"))?;
        let (start, end) = trim_range(start, end, self.trim_duration);
        self.trim_start = start;
        self.trim_end = end;
        self.set_trim_fields();
        if end - start < MIN_TRIM_SECONDS - 1e-6 {
            return Err(format!(
                "trimmed clip must be at least {:.1} seconds",
                MIN_TRIM_SECONDS
            ));
        }
        Ok((start, end))
    }

    fn save_settings(&mut self) {
        if self.settings_saving {
            return;
        }
        let Some(mut cfg) = self.settings_base.clone() else {
            self.settings_error = "Settings have not loaded yet".to_string();
            return;
        };
        let parse_int = |text: &str, name: &str| -> Result<i32, String> {
            text.trim()
                .parse::<i32>()
                .map_err(|_| format!("{name} must be a whole number"))
        };
        let fps = match parse_int(&self.fps, "frame rate") {
            Ok(v) => v,
            Err(e) => {
                self.settings_error = e;
                return;
            }
        };
        let buffer = match parse_int(&self.buffer_seconds, "replay buffer") {
            Ok(v) => v,
            Err(e) => {
                self.settings_error = e;
                return;
            }
        };
        let clip_seconds = match parse_int(&self.clip_seconds, "clip length") {
            Ok(v) => v,
            Err(e) => {
                self.settings_error = e;
                return;
            }
        };
        let volume: f64 = match self.sound_volume.trim().parse() {
            Ok(v) => v,
            Err(_) => {
                self.settings_error = "Chime volume must be a number between 0 and 1".to_string();
                return;
            }
        };
        let extras = match parse_extra_tracks_inline(&self.extras) {
            Ok(v) => v,
            Err(e) => {
                self.settings_error = e;
                return;
            }
        };
        let custom_games = match parse_custom_games_inline(&self.custom_games) {
            Ok(v) => v,
            Err(e) => {
                self.settings_error = format!("Custom games: {e}");
                return;
            }
        };
        cfg.recording.fps = fps;
        cfg.recording.buffer_seconds = buffer;
        cfg.recording.clip_seconds = clip_seconds;
        cfg.output.directory = self.output_dir.trim().to_string();
        cfg.hotkey.key = self.hotkey.trim().to_string();
        cfg.autostart = self.autostart;
        cfg.sound.enabled = self.sound_enabled;
        cfg.sound.volume = volume;
        cfg.audio.mic_enabled = self.mic_enabled;
        cfg.audio.mic_device = self.mic_device.clone();
        cfg.audio.game_enabled = self.game_enabled;
        cfg.audio.exclusions = self
            .exclusions
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        cfg.audio.discord_enabled = self.discord_enabled;
        cfg.audio.discord_app = self.discord_app.trim().to_string();
        cfg.audio.extra_tracks = extras;
        cfg.games.custom = custom_games;
        cfg.share.s3.endpoint = self.s3_endpoint.trim().to_string();
        cfg.share.s3.region = self.s3_region.trim().to_string();
        cfg.share.s3.bucket = self.s3_bucket.trim().to_string();
        cfg.share.s3.prefix = self.s3_prefix.trim().to_string();
        cfg.share.s3.public_base_url = self.s3_public.trim().to_string();
        cfg.share.s3.path_style = self.s3_path_style;
        self.settings_saving = true;
        self.settings_message = "Saving settings...".to_string();
        self.settings_error.clear();
        self.send(ClientCommand::SaveSettings(SettingsUpdate {
            config: cfg,
            s3_access_key: Some(self.s3_access.clone()),
            s3_secret_key: Some(self.s3_secret.clone()),
        }));
    }

    fn thumbnail(&mut self, ctx: &egui::Context, path: &str) -> Option<egui::TextureHandle> {
        if path.is_empty() {
            return None;
        }
        if let Some(tex) = self.thumb_cache.get(path) {
            return Some(tex.clone());
        }
        if self.thumb_failed.contains(path) {
            return None;
        }
        match image::open(path) {
            Ok(img) => {
                let rgba = img.to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                let image =
                    egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw().as_slice());
                let tex =
                    ctx.load_texture(format!("thumb:{path}"), image, egui::TextureOptions::LINEAR);
                self.thumb_cache.insert(path.to_string(), tex.clone());
                Some(tex)
            }
            Err(_) => {
                self.thumb_failed.insert(path.to_string());
                None
            }
        }
    }

    fn display_title(meta: &ClipMeta) -> String {
        if !meta.title.trim().is_empty() {
            meta.title.clone()
        } else if !meta.game.trim().is_empty() {
            meta.game.clone()
        } else {
            meta.id.clone()
        }
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Outtakes").size(20.0).strong());
            ui.add_space(8.0);
            let status_text = if let Some(err) = &self.status_error {
                format!("Daemon unavailable: {err}")
            } else if let Some(st) = &self.status {
                if !st.error.is_empty() {
                    format!("Recorder error: {}", st.error)
                } else if st.saving {
                    "Saving clip...".to_string()
                } else if !st.healthy {
                    "Starting recorder...".to_string()
                } else {
                    format!("Recording (buffer ready) - {}", st.hotkey)
                }
            } else {
                "Connecting to daemon...".to_string()
            };
            let color = if self.status_error.is_some()
                || self
                    .status
                    .as_ref()
                    .map(|s| !s.error.is_empty())
                    .unwrap_or(false)
            {
                Color32::from_rgb(220, 60, 60)
            } else {
                ui.visuals().weak_text_color()
            };
            ui.label(RichText::new(status_text).small().color(color));
            ui.add_space(12.0);
            let save_disabled = self
                .status
                .as_ref()
                .map(|s| !s.error.is_empty())
                .unwrap_or(false);
            if ui
                .add(Button::primary("Save clip now").disabled(save_disabled))
                .clicked()
            {
                self.send(ClientCommand::SaveClip);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(Button::new("Settings").selected(self.page == Page::Settings))
                    .clicked()
                {
                    self.page = Page::Settings;
                    self.send(ClientCommand::LoadSettings);
                }
                if ui
                    .add(Button::new("Clips").selected(self.page == Page::Clips))
                    .clicked()
                {
                    self.page = Page::Clips;
                }
            });
        });
        if !self.tray_up {
            ui.label(
                RichText::new(
                    "No tray icon on this desktop, so closing this window stops the recorder.",
                )
                .small()
                .weak(),
            );
        }
        if !self.message.is_empty() {
            ui.label(RichText::new(&self.message).small().weak());
        }
        if !self.error.is_empty() {
            ui.label(
                RichText::new(&self.error)
                    .small()
                    .color(Color32::from_rgb(220, 60, 60)),
            );
        }
        ui.separator();
    }

    fn clips_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut clicked_id: Option<String> = None;
        egui::Panel::left("clips-sidebar")
            .resizable(false)
            .exact_size(330.0)
            .show(ui, |ui| {
                let mut search_changed = false;
                let resp = Input::search(&mut self.search)
                    .placeholder("Search clips, games, tags")
                    .show(ui);
                if resp.response.changed() {
                    search_changed = true;
                }
                let _ = search_changed;
                ui.add_space(6.0);
                let filter = self.search.trim().to_lowercase();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for i in 0..self.clips.len() {
                            let view = self.clips[i].clone();
                            if !filter.is_empty() {
                                let hay = format!(
                                    "{} {} {} {}",
                                    view.meta.title,
                                    view.meta.game,
                                    view.meta.tags.join(" "),
                                    view.meta.id
                                )
                                .to_lowercase();
                                if !hay.contains(&filter) {
                                    continue;
                                }
                            }
                            let selected = view.meta.id == self.selected_id;
                            let thumb = self.thumbnail(ctx, &view.thumb_path);
                            let title = Self::display_title(&view.meta);
                            let mut parts = vec![format!("{:.1}s", view.meta.duration)];
                            if !view.meta.game.is_empty() {
                                parts.push(view.meta.game.clone());
                            }
                            if view.meta.versions.len() > 1
                                && view.meta.active_file
                                    != view
                                        .meta
                                        .versions
                                        .first()
                                        .map(|v| v.file.clone())
                                        .unwrap_or_default()
                            {
                                parts.push("trimmed".to_string());
                            }
                            if !view.meta.tags.is_empty() {
                                parts.push(format!("#{}", view.meta.tags.join(" #")));
                            }
                            let meta = parts.join(" - ");
                            let desired = egui::vec2(ui.available_width(), 64.0);
                            let (rect, response) =
                                ui.allocate_exact_size(desired, egui::Sense::click());
                            let fill = if selected {
                                ui.visuals().selection.bg_fill.gamma_multiply(0.35)
                            } else if response.hovered() {
                                ui.visuals().widgets.hovered.bg_fill
                            } else {
                                Color32::TRANSPARENT
                            };
                            ui.painter()
                                .rect_filled(rect, egui::CornerRadius::same(6), fill);
                            let content_rect = rect.shrink2(egui::vec2(8.0, 6.0));
                            let mut child = ui.new_child(
                                egui::UiBuilder::new()
                                    .max_rect(content_rect)
                                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
                            );
                            let (thumb_rect, _) = child
                                .allocate_exact_size(egui::vec2(72.0, 42.0), egui::Sense::hover());
                            if let Some(tex) = &thumb {
                                child.painter().image(
                                    tex.id(),
                                    thumb_rect,
                                    egui::Rect::from_min_max(
                                        egui::pos2(0.0, 0.0),
                                        egui::pos2(1.0, 1.0),
                                    ),
                                    Color32::WHITE,
                                );
                            } else {
                                child.painter().rect_filled(
                                    thumb_rect,
                                    egui::CornerRadius::same(4),
                                    ui.visuals().widgets.inactive.bg_fill,
                                );
                                child.painter().text(
                                    thumb_rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    "video",
                                    egui::FontId::default(),
                                    ui.visuals().weak_text_color(),
                                );
                            }
                            child.add_space(8.0);
                            child.vertical(|ui| {
                                ui.set_width((content_rect.width() - 88.0).max(40.0));
                                ui.label(RichText::new(title).strong());
                                ui.label(RichText::new(meta).small().weak());
                            });
                            if response.clicked() {
                                clicked_id = Some(view.meta.id.clone());
                            }
                        }
                    });
            });
        if let Some(id) = clicked_id {
            if id != self.selected_id {
                self.selected_id = id;
                if let Some(view) = self
                    .clips
                    .iter()
                    .find(|c| c.meta.id == self.selected_id)
                    .cloned()
                {
                    self.load_detail(ctx, view);
                }
            }
        }

        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("detail-scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    self.clip_detail(ui, ctx);
                });
        });
    }

    fn clip_detail(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let view = self
            .clips
            .iter()
            .find(|c| c.meta.id == self.selected_id)
            .cloned();
        let Some(view) = view else {
            ui.vertical_centered(|ui| {
                ui.add_space(80.0);
                ui.label(RichText::new("No clips yet").size(18.0).strong());
                ui.label("Press F9 while playing a game to save the last 30 seconds.");
            });
            return;
        };
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if self.editing_title {
                let resp = Input::new(&mut self.title_input).width(360.0).show(ui);
                if self.focus_title {
                    resp.response.request_focus();
                    self.focus_title = false;
                }
                let tint = ui.visuals().text_color();
                let save = ui
                    .add(
                        Button::icon_only(Icons::Check.image(tint, 16.0))
                            .tooltip("Save title")
                            .accessibility_label("Save title"),
                    )
                    .clicked();
                let cancel = ui
                    .add(
                        Button::icon_only(Icons::Cancel.image(tint, 16.0))
                            .tooltip("Cancel")
                            .accessibility_label("Cancel title editing"),
                    )
                    .clicked();
                let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
                if cancel || escape {
                    self.editing_title = false;
                    self.focus_title = false;
                    self.title_input = view.meta.title.clone();
                } else if resp.submitted || save {
                    let id = self.selected_id.clone();
                    self.send(ClientCommand::UpdateClip {
                        label: "Save title",
                        id,
                        title: self.title_input.clone(),
                        game: view.meta.game.clone(),
                        tags: view.meta.tags.join(", "),
                    });
                }
            } else {
                ui.label(
                    RichText::new(Self::display_title(&view.meta))
                        .size(22.0)
                        .strong(),
                );
                let tint = ui.visuals().text_color();
                let edit = ui.add(
                    Button::icon_only(Icons::Edit.image(tint, 16.0))
                        .tooltip("Edit title")
                        .accessibility_label("Edit title"),
                );
                if edit.clicked() {
                    self.editing_title = true;
                    self.focus_title = true;
                    self.title_input = view.meta.title.clone();
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(Button::destructive("Delete")).clicked() {
                    self.confirm_delete = true;
                }
                if ui.add(Button::new("Open folder")).clicked() {
                    let id = self.selected_id.clone();
                    self.send(ClientCommand::RevealClip { id });
                }
            });
        });
        let mut meta_parts = vec![format!("{:.1}s", view.meta.duration)];
        if view.meta.width > 0 && view.meta.height > 0 {
            meta_parts.push(format!("{}x{}", view.meta.width, view.meta.height));
        }
        if !view.meta.game.is_empty() {
            meta_parts.push(view.meta.game.clone());
        }
        if !view.meta.tracks.is_empty() {
            meta_parts.push(format!("tracks: {}", view.meta.tracks.join(", ")));
        }
        ui.label(RichText::new(meta_parts.join(" - ")).small().weak());
        ui.add_space(8.0);

        // Video surface
        let video_height = 360.0;
        let width = ui.available_width().min(760.0);
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(width, video_height), egui::Sense::click());
        let painter = ui.painter_at(rect);
        painter.rect_filled(
            rect,
            egui::CornerRadius::same(6),
            Color32::from_rgb(12, 12, 14),
        );
        if let Some(tex) = &self.video_texture {
            let tex_size = tex.resolution_vec2();
            let scale = (rect.width() / tex_size.x).min(rect.height() / tex_size.y);
            let size = tex_size * scale;
            let image_rect = egui::Rect::from_center_size(rect.center(), size);
            painter.image(
                tex.id(),
                image_rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            let text = if let Some(err) = &self.video_error {
                format!("Video unavailable: {err}")
            } else if self.loaded_key.is_empty() {
                "Select a clip to preview".to_string()
            } else {
                "Loading video...".to_string()
            };
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                text,
                egui::FontId::proportional(14.0),
                Color32::from_gray(170),
            );
        }
        if let Some(err) = &self.video_error {
            if self.video_texture.is_some() {
                painter.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    format!("Video error: {err}"),
                    egui::FontId::proportional(14.0),
                    Color32::from_rgb(230, 90, 90),
                );
            }
        }
        if response.clicked() {
            self.toggle_play();
        }
        let can_trim = self.trim_duration >= MIN_TRIM_SECONDS;
        let position = self
            .player
            .as_ref()
            .and_then(|p| p.position())
            .unwrap_or(0.0);
        let row_width = ui.available_width();
        ui.allocate_ui_with_layout(
            egui::vec2(row_width, crate::timeline::TIMELINE_HEIGHT),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                let (icon, tip) = if self.video_playing {
                    (Icons::Pause, "Pause")
                } else {
                    (Icons::Play, "Play")
                };
                let tint = ui.visuals().text_color();
                let play_button = Button::icon_only(icon.image(tint, 18.0))
                    .tooltip(tip)
                    .accessibility_label(tip);
                if ui.add(play_button).clicked() {
                    self.toggle_play();
                }
                ui.add_space(4.0);
                let time_text = format!(
                    "{} / {}",
                    format_timestamp(position),
                    format_timestamp(self.trim_duration)
                );
                if can_trim {
                    let timeline_width = (ui.available_width() - 150.0).max(120.0);
                    let output = timeline_show(
                        ui,
                        &mut self.trim_timeline,
                        timeline_width,
                        self.trim_duration,
                        &mut self.trim_start,
                        &mut self.trim_end,
                        position,
                        self.player.is_some(),
                    );
                    if output.start_changed || output.end_changed {
                        self.set_trim_fields();
                    }
                    if output.loop_start {
                        self.start_trim_loop();
                    } else if let Some(sec) = output.seek {
                        self.seek_video(sec);
                    }
                }
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(RichText::new(time_text).monospace())
                        .wrap_mode(egui::TextWrapMode::Extend),
                );
                ui.add_space(8.0);
            },
        );
        ui.add_space(6.0);

        // Trim controls directly below the seek bar.
        let can_trim = self.trim_duration >= MIN_TRIM_SECONDS;
        let trim_row_width = ui.available_width();
        let mut start_resp = None;
        let mut end_resp = None;
        ui.allocate_ui_with_layout(
            egui::vec2(trim_row_width, 36.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.label(RichText::new("Start").small().weak());
                start_resp = Some(
                    Input::new(&mut self.trim_start_field)
                        .width(110.0)
                        .placeholder("m:ss.s")
                        .show(ui),
                );
                ui.add_space(6.0);
                ui.label(RichText::new("End").small().weak());
                end_resp = Some(
                    Input::new(&mut self.trim_end_field)
                        .width(110.0)
                        .placeholder("m:ss.s")
                        .show(ui),
                );
                ui.add_space(8.0);
                if ui
                    .add(Button::primary("Trim clip").disabled(self.trimming || !can_trim))
                    .clicked()
                {
                    match self.read_trim_fields() {
                        Ok((start, end)) => {
                            let id = self.selected_id.clone();
                            self.trimming = true;
                            self.set_message("Trimming clip...");
                            self.send(ClientCommand::TrimClip { id, start, end });
                        }
                        Err(err) => self.set_error(format!("Trim: {err}")),
                    }
                }
                let show_versions = self.version_choices.len() > 1;
                if show_versions {
                    let current_label = self
                        .version_choices
                        .get(self.version_idx)
                        .map(|v| version_label(v, self.version_idx))
                        .unwrap_or_else(|| "Original".to_string());
                    egui::ComboBox::from_id_salt("version-select")
                        .selected_text(current_label)
                        .show_ui(ui, |ui| {
                            for i in 0..self.version_choices.len() {
                                let label = version_label(&self.version_choices[i], i);
                                ui.selectable_value(&mut self.version_idx, i, label);
                            }
                        });
                    if ui
                        .add(Button::new("Restore version").disabled(self.trimming))
                        .clicked()
                    {
                        if let Some(version) = self.version_choices.get(self.version_idx).cloned() {
                            let id = self.selected_id.clone();
                            self.set_message("Restoring version...");
                            self.send(ClientCommand::RestoreVersion {
                                id,
                                file: version.file,
                            });
                        }
                    }
                }
            },
        );
        if let (Some(start_resp), Some(end_resp)) = (start_resp, end_resp) {
            if !self.trim_syncing && can_trim {
                if start_resp.response.changed() || end_resp.response.changed() {
                    if let (Ok(s), Ok(e)) = (
                        parse_timestamp(&self.trim_start_field),
                        parse_timestamp(&self.trim_end_field),
                    ) {
                        let (s, e) = trim_range(s, e, self.trim_duration);
                        self.trim_start = s;
                        self.trim_end = e;
                    }
                }
                if start_resp.submitted || end_resp.submitted {
                    if let Ok((s, _)) = self.read_trim_fields() {
                        self.seek_video(s);
                    }
                }
            }
        }
        if can_trim {
            ui.label(
                RichText::new(format!(
                    "Selected {} of {}",
                    format_timestamp((self.trim_end - self.trim_start).max(0.0)),
                    format_timestamp(self.trim_duration)
                ))
                .small()
                .weak(),
            );
        }
        ui.add_space(10.0);

        // Details
        let meta_group = GroupBox::new().title("Details").show(ui, |ui| {
            ui.set_max_width(680.0);
            ui.label("Game");
            ui.add(Input::new(&mut self.game_input));
            ui.label("Tags");
            ui.add(Input::new(&mut self.tags_input));
            if ui.add(Button::primary("Save details")).clicked() {
                let id = self.selected_id.clone();
                self.send(ClientCommand::UpdateClip {
                    label: "Save details",
                    id,
                    title: self.title_input.clone(),
                    game: self.game_input.clone(),
                    tags: self.tags_input.clone(),
                });
            }
        });
        let _ = meta_group;
        ui.add_space(10.0);

        // Share
        GroupBox::new().title("Share").show(ui, |ui| {
            ui.set_max_width(720.0);
            ui.label(
                RichText::new(
                    "Re-encode a lower-quality copy and upload it to your S3-compatible server.",
                )
                .small()
                .weak(),
            );
            let preset_label = SHARE_PRESETS
                .get(self.share_preset_idx)
                .map(|p| p.label)
                .unwrap_or("Good");
            ui.horizontal(|ui| {
                ui.label("Preset");
                egui::ComboBox::from_id_salt("share-preset")
                    .selected_text(preset_label)
                    .show_ui(ui, |ui| {
                        for (i, preset) in SHARE_PRESETS.iter().enumerate() {
                            ui.selectable_value(&mut self.share_preset_idx, i, preset.label);
                        }
                    });
                if ui.add(Button::primary("Share")).clicked() {
                    let id = self.selected_id.clone();
                    let preset = SHARE_PRESETS
                        .get(self.share_preset_idx)
                        .map(|p| p.id)
                        .unwrap_or("good")
                        .to_string();
                    self.set_message("Preparing share copy...");
                    self.send(ClientCommand::ShareClip { id, preset });
                }
            });
            let preset_id = SHARE_PRESETS
                .get(self.share_preset_idx)
                .map(|p| p.id)
                .unwrap_or("good");
            let rec = view.meta.shares.get(preset_id);
            let (status_text, link) = match rec {
                None => ("Not shared yet".to_string(), String::new()),
                Some(rec) if rec.status.is_empty() => ("Not shared yet".to_string(), String::new()),
                Some(rec) => {
                    let text = match rec.status.as_str() {
                        "encoding" => "Encoding share copy...".to_string(),
                        "uploading" => "Uploading...".to_string(),
                        "error" => format!("Share failed: {}", rec.error),
                        "done" => format!("Shared: {}", rec.url),
                        other => other.to_string(),
                    };
                    (text, rec.url.clone())
                }
            };
            ui.horizontal(|ui| {
                ui.label(RichText::new(&status_text).small().weak());
                if ui
                    .add(Button::new("Copy link").disabled(link.is_empty()))
                    .clicked()
                {
                    ui.ctx().copy_text(link.clone());
                    self.set_message("Share link copied");
                }
            });
            let mut link_value = link;
            ui.add_enabled(
                false,
                egui::TextEdit::singleline(&mut link_value).hint_text("Share link"),
            );
        });
        ui.add_space(10.0);

        let answer = AlertDialog::new("delete-clip")
            .title("Delete clip?")
            .description("This removes the clip, all its versions and local share copies. This cannot be undone.")
            .confirm()
            .ok_text("Delete")
            .destructive()
            .show(ctx, &mut self.confirm_delete);
        if answer.action == Some(AlertDialogAction::Ok) {
            let id = self.selected_id.clone();
            self.send(ClientCommand::DeleteClip { id });
        }
    }

    fn settings_page(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("settings-scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_max_width(680.0);
                    if !self.settings_loaded {
                        ui.label("Loading settings...");
                        return;
                    }
                    GroupBox::new().title("General").show(ui, |ui| {
                        ui.add(Toggle::new(&mut self.autostart, "Start at login"));
                        ui.label(RichText::new("Launch the tray daemon hidden when you log in.").small().weak());
                        ui.add_space(6.0);
                        ui.add(Toggle::new(&mut self.sound_enabled, "Saved clip sound"));
                        ui.label("Chime volume (0 to 1)");
                        ui.add(Input::new(&mut self.sound_volume).width(160.0));
                    });
                    ui.add_space(10.0);
                    GroupBox::new().title("Recording").show(ui, |ui| {
                        ui.label(RichText::new("gpu-screen-recorder records the full display continuously while Outtakes is running.").small().weak());
                        text_field(ui, "Frame rate (fps)", &mut self.fps);
                        text_field(ui, "Replay buffer (seconds)", &mut self.buffer_seconds);
                        text_field(ui, "Clip length (seconds)", &mut self.clip_seconds);
                        text_field(ui, "Clips folder", &mut self.output_dir);
                        text_field(ui, "Clip hotkey (F1 to F12, letters, Insert...)", &mut self.hotkey);
                    });
                    ui.add_space(10.0);
                    GroupBox::new().title("Audio tracks").show(ui, |ui| {
                        ui.add(Toggle::new(&mut self.mic_enabled, "Microphone track"));
                        ui.label(RichText::new("Capture the default input or a pinned device.").small().weak());
                        if self.mic_enabled {
                            let selected = if self.mic_device.is_empty() {
                                "Default input".to_string()
                            } else {
                                self.audio_devices
                                    .iter()
                                    .find(|d| d.name == self.mic_device)
                                    .map(|d| {
                                        if d.description.trim().is_empty() {
                                            d.name.clone()
                                        } else {
                                            d.description.clone()
                                        }
                                    })
                                    .unwrap_or_else(|| self.mic_device.clone())
                            };
                            ui.horizontal(|ui| {
                                ui.label("Microphone device");
                                egui::ComboBox::from_id_salt("mic-device")
                                    .selected_text(selected)
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut self.mic_device, String::new(), "Default input");
                                        for dev in self.audio_devices.clone() {
                                            let label = if dev.description.trim().is_empty() {
                                                dev.name.clone()
                                            } else {
                                                dev.description.clone()
                                            };
                                            ui.selectable_value(&mut self.mic_device, dev.name.clone(), label);
                                        }
                                    });
                            });
                            ui.label(RichText::new("Default follows the system input").small().weak());
                        }
                        ui.add_space(6.0);
                        ui.add(Toggle::new(&mut self.game_enabled, "Game track"));
                        ui.label(RichText::new("Capture all app audio except the exclusions below.").small().weak());
                        text_field(ui, "Game track exclusions (comma separated app names)", &mut self.exclusions);
                        ui.add_space(6.0);
                        ui.add(Toggle::new(&mut self.discord_enabled, "Discord track"));
                        ui.label("Discord app name");
                        ui.add(Input::new(&mut self.discord_app).width(300.0));
                        text_field(ui, "Extra app tracks (Name=app; Name2=app2)", &mut self.extras);
                        let streams = if self.app_streams.is_empty() {
                            "none right now".to_string()
                        } else {
                            self.app_streams.join(", ")
                        };
                        ui.label(
                            RichText::new(format!(
                                "App audio tracks come from PipeWire. Active app streams: {streams}"
                            ))
                            .small()
                            .weak(),
                        );
                    });
                    ui.add_space(10.0);
                    GroupBox::new().title("Games").show(ui, |ui| {
                        ui.label(
                            RichText::new("Game list supplies clip tags. Custom format: Name | match1, match2; separate entries with semicolons.")
                                .small()
                                .weak(),
                        );
                        ui.label("Custom games");
                        ui.add(egui::TextEdit::multiline(&mut self.custom_games).desired_width(f32::INFINITY).desired_rows(2));
                    });
                    ui.add_space(10.0);
                    GroupBox::new().title("Share (S3-compatible)").show(ui, |ui| {
                        ui.label(
                            RichText::new("Share copies upload with static credentials. The public base URL serves the bucket path, for example a reverse proxy or tunnel.")
                                .small()
                                .weak(),
                        );
                        text_field(ui, "Endpoint URL", &mut self.s3_endpoint);
                        ui.add(Toggle::new(&mut self.s3_path_style, "Path-style URLs"));
                        ui.label(
                            RichText::new("Turn off for buckets that use virtual-hosted-style URLs, such as newer Railway buckets.")
                                .small()
                                .weak(),
                        );
                        text_field(ui, "Region", &mut self.s3_region);
                        text_field(ui, "Bucket", &mut self.s3_bucket);
                        text_field(ui, "Path prefix", &mut self.s3_prefix);
                        text_field(ui, "Public base URL", &mut self.s3_public);
                        text_field(ui, "Access key", &mut self.s3_access);
                        ui.label("Secret key");
                        ui.add(Input::new(&mut self.s3_secret).password().width(360.0));
                    });
                    ui.add_space(10.0);
                    if !self.settings_error.is_empty() {
                        ui.label(
                            RichText::new(&self.settings_error)
                                .small()
                                .color(Color32::from_rgb(220, 60, 60)),
                        );
                    } else if !self.settings_message.is_empty() {
                        ui.label(RichText::new(&self.settings_message).small().weak());
                    }
                    if ui
                        .add(Button::primary("Save settings").disabled(self.settings_saving))
                        .clicked()
                    {
                        self.save_settings();
                    }
                    ui.add_space(10.0);
                });
        });
    }
}

fn preview_dimensions(width: i32, height: i32) -> Option<(u32, u32)> {
    if width <= 0 || height <= 0 {
        return None;
    }
    const MAX_WIDTH: f64 = 640.0;
    const MAX_HEIGHT: f64 = 360.0;
    let w = width as f64;
    let h = height as f64;
    let scale = (MAX_WIDTH / w).min(MAX_HEIGHT / h).min(1.0);
    let tw = ((w * scale) / 2.0).round().max(1.0) * 2.0;
    let th = ((h * scale) / 2.0).round().max(1.0) * 2.0;
    Some((tw as u32, th as u32))
}

fn text_field(ui: &mut egui::Ui, label: &str, value: &mut String) {
    ui.label(label);
    ui.add(Input::new(value).width(420.0));
}

fn version_label(v: &VersionInfo, idx: usize) -> String {
    let mut label = if idx == 0 {
        "Original".to_string()
    } else {
        format!("Trim {}", idx)
    };
    if idx == 0 && !v.kind.is_empty() && v.kind != "original" {
        label = v.kind.clone();
    }
    if v.duration > 0.0 {
        label = format!("{label} ({:.1}s)", v.duration);
    }
    label
}

impl eframe::App for OuttakesApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.show_requested.swap(false, Ordering::SeqCst) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        self.handle_events(&ctx);
        self.update_video(&ctx);
        if ctx.input(|i| i.key_pressed(egui::Key::Space)) {
            if matches!(self.page, Page::Clips) && !self.loaded_key.is_empty() {
                self.toggle_play();
            }
        }
        // Keep the 1 Hz poll and playhead/timeline reflections alive.
        ctx.request_repaint_after(Duration::from_millis(100));

        egui::Panel::top("clip-header").show(ui, |ui| {
            self.header(ui);
        });
        match self.page {
            Page::Clips => self.clips_page(ui, &ctx),
            Page::Settings => self.settings_page(ui),
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let quit_daemon = !self.tray_up;
        if let Some(player) = self.player.as_mut() {
            player.stop();
        }
        // Worker owns the runtime and client; shutdown consumes it.
        if let Some(worker) = self.worker.take() {
            worker.shutdown(quit_daemon);
        }
    }
}
