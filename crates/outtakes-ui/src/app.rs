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

const VIEWER_HEADER_H: f32 = 48.0;
const VIEWER_TRANSPORT_H: f32 = 44.0;
const VIEWER_FOOTER_H: f32 = 36.0;
const VIEWER_GAP: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Clips,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ViewerTool {
    None,
    Trim,
    Details,
    Upload,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CardAction {
    Open,
    Trim,
    Upload,
    Details,
    Reveal,
    Delete,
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
    viewer_open: bool,
    viewer_tool: ViewerTool,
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
    upload_setup_missing: Option<Vec<String>>,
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
            viewer_open: false,
            viewer_tool: ViewerTool::None,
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
            upload_setup_missing: None,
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
                                    if self.viewer_open {
                                        self.load_detail(ctx, view);
                                    }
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
                        } else if label == "Upload" {
                            self.set_message("Preparing upload...");
                        } else if label == "Delete" {
                            self.close_viewer();
                            self.set_message("Clip deleted");
                        } else if label == "Open folder" {
                            self.set_message("Opened clip folder");
                        } else {
                            self.set_message(format!("{label} complete"));
                        }
                    }
                    Err(err) => {
                        if label == "Upload" {
                            if let Some(missing) = parse_s3_setup_error(&err) {
                                self.upload_setup_missing = Some(missing);
                                self.error.clear();
                            } else {
                                self.set_error(format!("Upload: {err}"));
                            }
                        } else {
                            self.set_error(format!("{label}: {err}"));
                        }
                    }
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
        if let Some(st) = &self.status {
            self.last_clip_id = st.last_clip_id.clone();
        }
        self.clips = views;
        if self.clips.is_empty() {
            if self.viewer_open || !self.selected_id.is_empty() || !self.loaded_key.is_empty() {
                self.close_viewer();
            }
            return;
        }
        if !self.viewer_open {
            if !self.selected_id.is_empty()
                && !self.clips.iter().any(|c| c.meta.id == self.selected_id)
            {
                self.selected_id.clear();
            }
            return;
        }
        let Some(view) = self
            .clips
            .iter()
            .find(|c| c.meta.id == self.selected_id)
            .cloned()
        else {
            self.close_viewer();
            return;
        };
        let key = format!("{}|{}", view.meta.id, view.meta.active_file);
        if key != self.loaded_key {
            self.load_detail(ctx, view);
        }
    }

    fn filtered_clip_ids(&self) -> Vec<String> {
        let filter = self.search.trim().to_lowercase();
        self.clips
            .iter()
            .filter(|view| clip_matches_filter(view, &filter))
            .map(|view| view.meta.id.clone())
            .collect()
    }

    fn open_viewer(&mut self, ctx: &egui::Context, id: &str, tool: ViewerTool) {
        let Some(view) = self.clips.iter().find(|c| c.meta.id == id).cloned() else {
            return;
        };
        ctx.memory_mut(|memory| memory.stop_text_input());
        self.viewer_open = true;
        self.viewer_tool = tool;
        if tool == ViewerTool::Upload && !self.settings_loaded {
            self.send(ClientCommand::LoadSettings);
        }
        self.load_detail(ctx, view);
    }

    fn close_viewer(&mut self) {
        self.viewer_open = false;
        self.viewer_tool = ViewerTool::None;
        self.selected_id.clear();
        self.upload_setup_missing = None;
        self.clear_detail();
    }

    fn current_upload_missing(&self) -> Vec<String> {
        if let Some(missing) = &self.upload_setup_missing {
            return missing.clone();
        }
        if !self.settings_loaded {
            return Vec::new();
        }
        let mut missing = Vec::new();
        if self.s3_endpoint.trim().is_empty() {
            missing.push("Endpoint URL".to_string());
        }
        if self.s3_bucket.trim().is_empty() {
            missing.push("Bucket".to_string());
        }
        if self.s3_access.trim().is_empty() {
            missing.push("Access key".to_string());
        }
        if self.s3_secret.trim().is_empty() {
            missing.push("Secret key".to_string());
        }
        if self.s3_public.trim().is_empty() {
            missing.push("Public base URL".to_string());
        }
        missing
    }

    fn open_upload_settings(&mut self) {
        self.page = Page::Settings;
        self.message = "Configure S3-compatible upload settings, then save.".to_string();
        self.error.clear();
        self.close_viewer();
        if !self.settings_loaded {
            self.send(ClientCommand::LoadSettings);
        }
    }

    fn step_viewer(&mut self, ctx: &egui::Context, delta: isize) {
        let order = self.filtered_clip_ids();
        let Some(next) = step_clip_id(&order, &self.selected_id, delta) else {
            return;
        };
        if let Some(view) = self.clips.iter().find(|c| c.meta.id == next).cloned() {
            self.load_detail(ctx, view);
        }
    }

    fn handle_viewer_keys(&mut self, ctx: &egui::Context) {
        if !self.viewer_open || self.page != Page::Clips {
            return;
        }
        if self.editing_title {
            if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                self.editing_title = false;
                self.focus_title = false;
                if let Some(view) = self.clips.iter().find(|c| c.meta.id == self.selected_id) {
                    self.title_input = view.meta.title.clone();
                }
            }
            return;
        }
        if ctx.text_edit_focused() {
            return;
        }
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft)) {
            self.step_viewer(ctx, -1);
        } else if ctx
            .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight))
        {
            self.step_viewer(ctx, 1);
        }
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Space)) {
            self.toggle_play();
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
        self.upload_setup_missing = None;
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
        let mut action: Option<(CardAction, String)> = None;
        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let _ = Input::search(&mut self.search)
                    .placeholder("Search clips, games, tags")
                    .width(300.0)
                    .show(ui);
                let filter = self.search.trim().to_lowercase();
                let count = self
                    .clips
                    .iter()
                    .filter(|view| clip_matches_filter(view, &filter))
                    .count();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{count} clip{}", if count == 1 { "" } else { "s" }))
                            .small()
                            .weak(),
                    );
                });
            });
            ui.add_space(10.0);

            let filter = self.search.trim().to_lowercase();
            let visible: Vec<ClipView> = self
                .clips
                .iter()
                .filter(|view| clip_matches_filter(view, &filter))
                .cloned()
                .collect();
            if visible.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(80.0);
                    if self.clips.is_empty() {
                        ui.label(RichText::new("No clips yet").size(18.0).strong());
                        ui.label("Press F9 while playing a game to save the last 30 seconds.");
                    } else {
                        ui.label(RichText::new("No matching clips").size(18.0).strong());
                        ui.label("Try a different search.");
                    }
                });
                return;
            }

            egui::ScrollArea::vertical()
                .id_salt("clips-grid-scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let spacing = 16.0;
                    let min_card_w = 235.0;
                    let available = ui.available_width().max(1.0);
                    let columns =
                        (((available + spacing) / (min_card_w + spacing)).floor() as usize).max(1);
                    let card_w = ((available - spacing * columns.saturating_sub(1) as f32)
                        / columns as f32)
                        .floor()
                        .max(160.0);
                    let thumb_h = card_w * 9.0 / 16.0;
                    let card_h = thumb_h + 136.0;
                    for row in visible.chunks(columns) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = spacing;
                            for view in row {
                                if let Some(result) = self.clip_card(ui, ctx, view, card_w, card_h)
                                {
                                    action = Some(result);
                                }
                            }
                        });
                        ui.add_space(spacing);
                    }
                });
        });

        if let Some((card_action, id)) = action {
            match card_action {
                CardAction::Open => self.open_viewer(ctx, &id, ViewerTool::None),
                CardAction::Trim => self.open_viewer(ctx, &id, ViewerTool::Trim),
                CardAction::Upload => self.open_viewer(ctx, &id, ViewerTool::Upload),
                CardAction::Details => self.open_viewer(ctx, &id, ViewerTool::Details),
                CardAction::Reveal => self.send(ClientCommand::RevealClip { id }),
                CardAction::Delete => {
                    self.selected_id = id;
                    self.confirm_delete = true;
                }
            }
        }
    }

    fn clip_card(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        view: &ClipView,
        card_w: f32,
        card_h: f32,
    ) -> Option<(CardAction, String)> {
        let thumb = self.thumbnail(ctx, &view.thumb_path);
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(card_w, card_h), egui::Sense::click());
        let visuals = ui.visuals().clone();
        let hovered = response.hovered();
        let fill = if hovered {
            visuals.widgets.hovered.bg_fill
        } else {
            visuals.widgets.inactive.bg_fill
        };
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(12), fill);
        if hovered {
            ui.painter().rect_stroke(
                rect,
                egui::CornerRadius::same(12),
                egui::Stroke::new(1.0, visuals.selection.bg_fill),
                egui::StrokeKind::Inside,
            );
        }

        let thumb_h = card_w * 9.0 / 16.0;
        let thumb_rect = egui::Rect::from_min_size(rect.min, egui::vec2(card_w, thumb_h));
        let painter = ui.painter_at(thumb_rect);
        painter.rect_filled(
            thumb_rect,
            egui::CornerRadius::same(12),
            Color32::from_rgb(12, 12, 14),
        );
        if let Some(tex) = &thumb {
            let tex_size = tex.resolution_vec2();
            let uv = cover_uv(tex_size.x / tex_size.y, 16.0 / 9.0);
            painter.image(tex.id(), thumb_rect, uv, Color32::WHITE);
        } else {
            painter.text(
                thumb_rect.center(),
                egui::Align2::CENTER_CENTER,
                "video",
                egui::FontId::proportional(13.0),
                Color32::from_gray(120),
            );
        }
        if view.meta.duration > 0.0 {
            let text = format_duration_badge(view.meta.duration);
            let galley =
                painter.layout_no_wrap(text, egui::FontId::monospace(11.0), Color32::WHITE);
            let pad = egui::vec2(7.0, 3.0);
            let size = galley.size() + pad * 2.0;
            let pill = egui::Rect::from_min_size(
                egui::pos2(
                    thumb_rect.right() - size.x - 10.0,
                    thumb_rect.bottom() - size.y - 10.0,
                ),
                size,
            );
            painter.rect_filled(
                pill,
                egui::CornerRadius::same(10),
                Color32::from_black_alpha(185),
            );
            painter.galley(pill.min + pad, galley, Color32::WHITE);
        }

        let body_rect = egui::Rect::from_min_max(
            egui::pos2(rect.left() + 12.0, thumb_rect.bottom() + 10.0),
            egui::pos2(rect.right() - 12.0, rect.bottom() - 10.0),
        );
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(body_rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        child.set_width(body_rect.width());
        child.add(
            egui::Label::new(RichText::new(Self::display_title(&view.meta)).strong()).truncate(),
        );
        child.add(egui::Label::new(RichText::new(clip_meta_line(view)).small().weak()).truncate());
        child.add_space(4.0);
        let (tagline, tagged) = clip_tagline(&view.meta);
        let tag_color = if tagged {
            visuals.hyperlink_color
        } else {
            visuals.weak_text_color()
        };
        child.add(egui::Label::new(RichText::new(tagline).small().color(tag_color)).truncate());
        child.add_space(8.0);

        let tint = visuals.text_color();
        let mut action = None;
        child.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let actions = [
                (CardAction::Trim, Icons::Trim, "Trim clip", false),
                (CardAction::Upload, Icons::Upload, "Upload clip", false),
                (CardAction::Details, Icons::Edit, "Clip details", false),
                (CardAction::Reveal, Icons::Folder, "Open folder", false),
                (CardAction::Delete, Icons::Delete, "Delete clip", true),
            ];
            for (kind, icon, tip, destructive) in actions {
                let mut button = Button::icon_only(icon.image(tint, 15.0))
                    .tooltip(tip)
                    .accessibility_label(tip);
                if destructive {
                    button = button.role(fastframe_ui::ButtonRole::Destructive);
                }
                if ui.add(button).clicked() {
                    action = Some(kind);
                }
            }
        });
        if let Some(kind) = action {
            return Some((kind, view.meta.id.clone()));
        }
        if response.clicked() {
            return Some((CardAction::Open, view.meta.id.clone()));
        }
        None
    }

    fn viewer_modal(&mut self, ctx: &egui::Context) {
        if self.page != Page::Clips || !self.viewer_open {
            return;
        }
        let Some(view) = self
            .clips
            .iter()
            .find(|c| c.meta.id == self.selected_id)
            .cloned()
        else {
            self.close_viewer();
            return;
        };
        let order = self.filtered_clip_ids();
        let index = order.iter().position(|id| id == &view.meta.id).unwrap_or(0);
        let total = order.len().max(1);
        let prev_available = step_clip_id(&order, &view.meta.id, -1).is_some();
        let next_available = step_clip_id(&order, &view.meta.id, 1).is_some();

        let screen = ctx.content_rect().size();
        let (outer_w, outer_h) = modal_outer_size(screen.x, screen.y);
        let pad = 16.0;
        let inner_w = (outer_w - pad * 2.0).max(240.0);
        let inner_h = (outer_h - pad * 2.0).max(220.0);
        let tool_open = self.viewer_tool != ViewerTool::None;
        let heights = viewer_heights(inner_h, tool_open);

        let visuals = ctx.style_of(ctx.theme()).visuals.clone();
        let frame = egui::Frame::new()
            .fill(visuals.window_fill)
            .stroke(visuals.window_stroke)
            .corner_radius(egui::CornerRadius::same(16))
            .inner_margin(egui::Margin::same(pad as i8));

        let mut close_requested = false;
        let mut step_requested: Option<isize> = None;
        let modal = egui::Modal::new(egui::Id::unique("clip-viewer"))
            .backdrop_color(Color32::from_black_alpha(185))
            .frame(frame);
        let modal_response = modal.show(ctx, |ui| {
            ui.set_width(inner_w);

            // Header
            let header_h = VIEWER_HEADER_H;
            let (header_rect, _) =
                ui.allocate_exact_size(egui::vec2(inner_w, header_h), egui::Sense::hover());
            let mut header = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(header_rect)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            let controls_w = 200.0;
            let title_w = (inner_w - controls_w).max(120.0);
            let (title_rect, _) =
                header.allocate_exact_size(egui::vec2(title_w, header_h), egui::Sense::hover());
            let mut title_ui = header.new_child(
                egui::UiBuilder::new()
                    .max_rect(title_rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            title_ui.set_width(title_rect.width());
            if self.editing_title {
                title_ui.horizontal(|ui| {
                    let resp = Input::new(&mut self.title_input)
                        .width((title_rect.width() - 76.0).max(120.0))
                        .show(ui);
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
                    if cancel {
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
                });
            } else {
                title_ui.horizontal(|ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(Self::display_title(&view.meta))
                                .size(18.0)
                                .strong(),
                        )
                        .truncate(),
                    );
                    let tint = ui.visuals().text_color();
                    if ui
                        .add(
                            Button::icon_only(Icons::Edit.image(tint, 15.0))
                                .tooltip("Edit title")
                                .accessibility_label("Edit title"),
                        )
                        .clicked()
                    {
                        self.editing_title = true;
                        self.focus_title = true;
                        self.title_input = view.meta.title.clone();
                    }
                });
            }
            title_ui.add(
                egui::Label::new(RichText::new(clip_header_meta(&view)).small().weak()).truncate(),
            );

            header.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let tint = ui.visuals().text_color();
                if ui
                    .add(
                        Button::icon_only(Icons::Cancel.image(tint, 16.0))
                            .tooltip("Close")
                            .accessibility_label("Close clip viewer"),
                    )
                    .clicked()
                {
                    close_requested = true;
                }
                if ui
                    .add(
                        Button::icon_only(Icons::ChevronRight.image(tint, 16.0))
                            .tooltip("Next clip (Right arrow)")
                            .accessibility_label("Next clip")
                            .disabled(!next_available),
                    )
                    .clicked()
                {
                    step_requested = Some(1);
                }
                if ui
                    .add(
                        Button::icon_only(Icons::ChevronLeft.image(tint, 16.0))
                            .tooltip("Previous clip (Left arrow)")
                            .accessibility_label("Previous clip")
                            .disabled(!prev_available),
                    )
                    .clicked()
                {
                    step_requested = Some(-1);
                }
                ui.label(
                    RichText::new(format!("{} / {}", index + 1, total))
                        .small()
                        .weak(),
                );
            });

            ui.add_space(VIEWER_GAP);

            // Video stage
            let (stage_rect, stage_response) =
                ui.allocate_exact_size(egui::vec2(inner_w, heights.stage_h), egui::Sense::click());
            let painter = ui.painter_at(stage_rect);
            painter.rect_filled(
                stage_rect,
                egui::CornerRadius::same(12),
                Color32::from_rgb(8, 8, 10),
            );
            let aspect = if view.meta.width > 0 && view.meta.height > 0 {
                view.meta.width as f32 / view.meta.height as f32
            } else if let Some(tex) = &self.video_texture {
                let size = tex.resolution_vec2();
                if size.y > 0.0 {
                    size.x / size.y
                } else {
                    16.0 / 9.0
                }
            } else {
                16.0 / 9.0
            };
            let (fit_w, fit_h) = fit_size(
                (stage_rect.width() - 2.0).max(1.0),
                (stage_rect.height() - 2.0).max(1.0),
                aspect,
            );
            let image_rect =
                egui::Rect::from_center_size(stage_rect.center(), egui::vec2(fit_w, fit_h));
            if let Some(tex) = &self.video_texture {
                painter.image(
                    tex.id(),
                    image_rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
                if !self.video_playing && self.video_error.is_none() {
                    painter.circle_filled(
                        image_rect.center(),
                        26.0,
                        Color32::from_black_alpha(140),
                    );
                    let play_rect =
                        egui::Rect::from_center_size(image_rect.center(), egui::vec2(24.0, 24.0));
                    fastframe_ui::Icon::Play.paint(&painter, play_rect, Color32::WHITE);
                }
            } else {
                let text = if let Some(err) = &self.video_error {
                    format!("Video unavailable: {err}")
                } else {
                    "Loading video...".to_string()
                };
                painter.text(
                    stage_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    text,
                    egui::FontId::proportional(14.0),
                    Color32::from_gray(170),
                );
            }
            if let Some(err) = &self.video_error {
                if self.video_texture.is_some() {
                    painter.text(
                        stage_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        format!("Video error: {err}"),
                        egui::FontId::proportional(14.0),
                        Color32::from_rgb(230, 90, 90),
                    );
                }
            }
            if stage_response.clicked() {
                self.toggle_play();
            }

            ui.add_space(VIEWER_GAP);

            // Transport row
            let (transport_rect, _) = ui.allocate_exact_size(
                egui::vec2(inner_w, VIEWER_TRANSPORT_H),
                egui::Sense::hover(),
            );
            let mut transport = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(transport_rect)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            transport.set_width(inner_w);
            let (icon, tip) = if self.video_playing {
                (Icons::Pause, "Pause")
            } else {
                (Icons::Play, "Play")
            };
            let tint = transport.visuals().text_color();
            if transport
                .add(
                    Button::icon_only(icon.image(tint, 18.0))
                        .tooltip(tip)
                        .accessibility_label(tip),
                )
                .clicked()
            {
                self.toggle_play();
            }
            transport.add_space(4.0);
            let position = self
                .player
                .as_ref()
                .and_then(|player| player.position())
                .unwrap_or(0.0);
            let duration = if self.trim_duration > 0.0 {
                self.trim_duration
            } else {
                view.meta.duration
            };
            let time_text = format!(
                "{} / {}",
                format_playback_time(position),
                format_playback_time(duration)
            );
            let bar_w = (transport.available_width() - 150.0).max(80.0);
            let (bar_rect, bar_response) = transport
                .allocate_exact_size(egui::vec2(bar_w, 24.0), egui::Sense::click_and_drag());
            let track =
                egui::Rect::from_center_size(bar_rect.center(), egui::vec2(bar_rect.width(), 6.0));
            let bar_painter = transport.painter_at(bar_rect);
            let track_bg = transport.visuals().widgets.inactive.bg_fill;
            let accent = transport.visuals().selection.bg_fill;
            bar_painter.rect_filled(track, egui::CornerRadius::same(3), track_bg);
            if duration > 0.0 {
                let frac = (position / duration).clamp(0.0, 1.0) as f32;
                let fill = egui::Rect::from_min_size(
                    track.min,
                    egui::vec2(track.width() * frac, track.height()),
                );
                bar_painter.rect_filled(fill, egui::CornerRadius::same(3), accent);
                bar_painter.circle_filled(
                    egui::pos2(track.left() + track.width() * frac, track.center().y),
                    5.0,
                    accent,
                );
            }
            if bar_response.clicked() || bar_response.dragged() {
                if let Some(pos) = bar_response.interact_pointer_pos() {
                    if duration > 0.0 {
                        let frac =
                            ((pos.x - bar_rect.left()) / bar_rect.width()).clamp(0.0, 1.0) as f64;
                        self.seek_video(frac * duration);
                    }
                }
            }
            transport.add_space(8.0);
            transport.add(
                egui::Label::new(RichText::new(time_text).monospace())
                    .wrap_mode(egui::TextWrapMode::Extend),
            );

            if tool_open {
                ui.add_space(VIEWER_GAP);
                let (tool_rect, _) = ui
                    .allocate_exact_size(egui::vec2(inner_w, heights.tool_h), egui::Sense::hover());
                let mut tool_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(tool_rect)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                tool_ui.set_width(inner_w);
                egui::ScrollArea::vertical()
                    .id_salt("viewer-tool-scroll")
                    .max_height(heights.tool_h)
                    .auto_shrink([false, false])
                    .show(&mut tool_ui, |ui| {
                        ui.set_width(inner_w);
                        self.viewer_tool_body(ui, &view);
                    });
            }

            ui.add_space(VIEWER_GAP);

            // Footer actions
            let (footer_rect, _) =
                ui.allocate_exact_size(egui::vec2(inner_w, VIEWER_FOOTER_H), egui::Sense::hover());
            let mut footer = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(footer_rect)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            footer.set_width(inner_w);
            for (tool, label) in [
                (ViewerTool::Trim, "Trim"),
                (ViewerTool::Details, "Details"),
                (ViewerTool::Upload, "Upload"),
            ] {
                let selected = self.viewer_tool == tool;
                if footer
                    .add(Button::new(label).small().selected(selected))
                    .clicked()
                {
                    self.viewer_tool = if selected { ViewerTool::None } else { tool };
                }
            }
            footer.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(Button::destructive("Delete").small()).clicked() {
                    self.confirm_delete = true;
                }
                if ui.add(Button::new("Open folder").small()).clicked() {
                    let id = self.selected_id.clone();
                    self.send(ClientCommand::RevealClip { id });
                }
                let (status, color) = if !self.error.is_empty() {
                    (self.error.clone(), Color32::from_rgb(220, 60, 60))
                } else if !self.message.is_empty() {
                    (self.message.clone(), ui.visuals().weak_text_color())
                } else {
                    (String::new(), ui.visuals().weak_text_color())
                };
                if !status.is_empty() {
                    ui.add(egui::Label::new(RichText::new(status).small().color(color)).truncate());
                }
            });
        });

        let should_close = close_requested || modal_response.should_close();
        if should_close {
            self.close_viewer();
        } else if let Some(delta) = step_requested {
            self.step_viewer(ctx, delta);
        }
    }

    fn viewer_tool_body(&mut self, ui: &mut egui::Ui, view: &ClipView) {
        match self.viewer_tool {
            ViewerTool::None => {}
            ViewerTool::Trim => {
                let can_trim = self.trim_duration >= MIN_TRIM_SECONDS;
                let position = self
                    .player
                    .as_ref()
                    .and_then(|player| player.position())
                    .unwrap_or(0.0);
                let row_width = ui.available_width();
                ui.allocate_ui_with_layout(
                    egui::vec2(row_width, crate::timeline::TIMELINE_HEIGHT),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        let timeline_width = (ui.available_width() - 138.0).max(120.0);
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
                        ui.add_space(4.0);
                        let time_text = format!(
                            "{} / {}",
                            format_timestamp(position),
                            format_timestamp(self.trim_duration)
                        );
                        ui.add(
                            egui::Label::new(RichText::new(time_text).monospace())
                                .wrap_mode(egui::TextWrapMode::Extend),
                        );
                    },
                );
                ui.add_space(4.0);
                let mut start_resp = None;
                let mut end_resp = None;
                ui.allocate_ui_with_layout(
                    egui::vec2(row_width, 34.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.label(RichText::new("Start").small().weak());
                        start_resp = Some(
                            Input::new(&mut self.trim_start_field)
                                .width(104.0)
                                .placeholder("m:ss.s")
                                .show(ui),
                        );
                        ui.add_space(4.0);
                        ui.label(RichText::new("End").small().weak());
                        end_resp = Some(
                            Input::new(&mut self.trim_end_field)
                                .width(104.0)
                                .placeholder("m:ss.s")
                                .show(ui),
                        );
                        ui.add_space(6.0);
                        if ui
                            .add(
                                Button::primary("Trim clip")
                                    .small()
                                    .disabled(self.trimming || !can_trim),
                            )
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
                        if self.version_choices.len() > 1 {
                            let current_label = self
                                .version_choices
                                .get(self.version_idx)
                                .map(|version| version_label(version, self.version_idx))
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
                                .add(Button::new("Restore").small().disabled(self.trimming))
                                .clicked()
                            {
                                if let Some(version) =
                                    self.version_choices.get(self.version_idx).cloned()
                                {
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
            }
            ViewerTool::Details => {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label("Game");
                        ui.add(Input::new(&mut self.game_input).width(280.0));
                    });
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.label("Tags");
                        ui.add(Input::new(&mut self.tags_input).width(280.0));
                    });
                });
                if ui.add(Button::primary("Save details").small()).clicked() {
                    let id = self.selected_id.clone();
                    self.send(ClientCommand::UpdateClip {
                        label: "Save details",
                        id,
                        title: self.title_input.clone(),
                        game: self.game_input.clone(),
                        tags: self.tags_input.clone(),
                    });
                }
            }
            ViewerTool::Upload => {
                let missing = self.current_upload_missing();
                if !missing.is_empty() {
                    let panel_fill = ui.visuals().widgets.inactive.bg_fill;
                    let stroke = ui.visuals().widgets.inactive.bg_stroke;
                    egui::Frame::new()
                        .fill(panel_fill)
                        .stroke(stroke)
                        .corner_radius(egui::CornerRadius::same(10))
                        .inner_margin(egui::Margin::same(12))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("Upload is not set up yet")
                                    .strong(),
                            );
                            ui.label(
                                "Go to Settings and configure your S3-compatible upload server before uploading clips.",
                            );
                            ui.label(
                                RichText::new(format!(
                                    "Still needed or invalid: {}",
                                    missing.join(", ")
                                ))
                                .small()
                                .weak(),
                            );
                            if ui.add(Button::primary("Open Settings").small()).clicked() {
                                self.open_upload_settings();
                            }
                        });
                    return;
                }
                ui.label(
                    RichText::new(
                        "Re-encode a lower-quality copy and upload it to your S3-compatible server.",
                    )
                    .small()
                    .weak(),
                );
                let preset_label = SHARE_PRESETS
                    .get(self.share_preset_idx)
                    .map(|preset| preset.label)
                    .unwrap_or("Good");
                ui.horizontal(|ui| {
                    ui.label("Preset");
                    egui::ComboBox::from_id_salt("upload-preset")
                        .selected_text(preset_label)
                        .show_ui(ui, |ui| {
                            for (i, preset) in SHARE_PRESETS.iter().enumerate() {
                                ui.selectable_value(&mut self.share_preset_idx, i, preset.label);
                            }
                        });
                    if ui.add(Button::primary("Upload").small()).clicked() {
                        let id = self.selected_id.clone();
                        let preset = SHARE_PRESETS
                            .get(self.share_preset_idx)
                            .map(|preset| preset.id)
                            .unwrap_or("good")
                            .to_string();
                        self.set_message("Preparing upload...");
                        self.send(ClientCommand::ShareClip { id, preset });
                    }
                });
                let preset_id = SHARE_PRESETS
                    .get(self.share_preset_idx)
                    .map(|preset| preset.id)
                    .unwrap_or("good");
                let rec = view.meta.shares.get(preset_id);
                let (status_text, link) = match rec {
                    None => ("Not uploaded yet".to_string(), String::new()),
                    Some(rec) if rec.status.is_empty() => {
                        ("Not uploaded yet".to_string(), String::new())
                    }
                    Some(rec) => {
                        let text = match rec.status.as_str() {
                            "encoding" => "Encoding upload copy...".to_string(),
                            "uploading" => "Uploading...".to_string(),
                            "error" => format!("Upload failed: {}", rec.error),
                            "done" => "Uploaded".to_string(),
                            other => other.to_string(),
                        };
                        (text, rec.url.clone())
                    }
                };
                ui.label(RichText::new(status_text).small().weak());
                if !link.is_empty() {
                    ui.horizontal(|ui| {
                        if ui.add(Button::new("Copy link").small()).clicked() {
                            ui.ctx().copy_text(link.clone());
                            self.set_message("Upload link copied");
                        }
                    });
                    let mut link_value = link;
                    ui.add_enabled(
                        false,
                        egui::TextEdit::singleline(&mut link_value).hint_text("Upload link"),
                    );
                }
            }
        }
    }

    fn delete_dialog(&mut self, ctx: &egui::Context) {
        let answer = AlertDialog::new("delete-clip")
            .title("Delete clip?")
            .description("This removes the clip, all its versions and local share copies. This cannot be undone.")
            .confirm()
            .ok_text("Delete")
            .destructive()
            .show(ctx, &mut self.confirm_delete);
        if answer.action == Some(AlertDialogAction::Ok) && !self.selected_id.is_empty() {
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
                    GroupBox::new().title("Upload (S3-compatible)").show(ui, |ui| {
                        ui.label(
                            RichText::new("Upload copies are encoded and stored with static credentials. The public base URL serves the bucket path, for example a reverse proxy or tunnel.")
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

struct ViewerHeights {
    stage_h: f32,
    tool_h: f32,
}

fn modal_outer_size(screen_w: f32, screen_h: f32) -> (f32, f32) {
    let width = (screen_w - 48.0).clamp(240.0, 1480.0);
    let height = (screen_h - 48.0).clamp(240.0, 940.0);
    (width, height)
}

fn viewer_heights(inner_h: f32, tool_open: bool) -> ViewerHeights {
    let gaps = if tool_open {
        VIEWER_GAP * 4.0
    } else {
        VIEWER_GAP * 3.0
    };
    let base = (inner_h - VIEWER_HEADER_H - VIEWER_TRANSPORT_H - VIEWER_FOOTER_H - gaps).max(80.0);
    let tool_h = if tool_open {
        let max_tool = (base - 80.0).max(0.0);
        (base * 0.3).clamp(120.0, 180.0).min(max_tool)
    } else {
        0.0
    };
    ViewerHeights {
        stage_h: (base - tool_h).max(80.0),
        tool_h,
    }
}

fn fit_size(max_w: f32, max_h: f32, aspect: f32) -> (f32, f32) {
    let aspect = if aspect.is_finite() && aspect > 0.0 {
        aspect
    } else {
        16.0 / 9.0
    };
    let width_at_full_height = max_h * aspect;
    if width_at_full_height <= max_w {
        (width_at_full_height, max_h)
    } else {
        (max_w, max_w / aspect)
    }
}

fn cover_uv(tex_aspect: f32, target_aspect: f32) -> egui::Rect {
    let tex_aspect = if tex_aspect.is_finite() && tex_aspect > 0.0 {
        tex_aspect
    } else {
        target_aspect
    };
    let (u0, v0, u1, v1) = if tex_aspect > target_aspect {
        let visible = target_aspect / tex_aspect;
        let margin = (1.0 - visible) / 2.0;
        (margin, 0.0, 1.0 - margin, 1.0)
    } else {
        let visible = tex_aspect / target_aspect;
        let margin = (1.0 - visible) / 2.0;
        (0.0, margin, 1.0, 1.0 - margin)
    };
    egui::Rect::from_min_max(egui::pos2(u0, v0), egui::pos2(u1, v1))
}

fn clip_matches_filter(view: &ClipView, filter_lower: &str) -> bool {
    if filter_lower.is_empty() {
        return true;
    }
    let hay = format!(
        "{} {} {} {}",
        view.meta.title,
        view.meta.game,
        view.meta.tags.join(" "),
        view.meta.id
    )
    .to_lowercase();
    hay.contains(filter_lower)
}

fn step_clip_id(ids: &[String], current: &str, delta: isize) -> Option<String> {
    let index = ids.iter().position(|id| id == current)?;
    let next = index as isize + delta;
    if next < 0 || next >= ids.len() as isize {
        return None;
    }
    Some(ids[next as usize].clone())
}

fn format_clip_date(created_at: &str) -> Option<String> {
    let date = chrono::DateTime::parse_from_rfc3339(created_at).ok()?;
    Some(
        date.with_timezone(&chrono::Local)
            .format("%b %d, %I:%M %p")
            .to_string(),
    )
}

fn format_file_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let value = bytes as f64;
    if value >= GB {
        format!("{:.1} GB", value / GB)
    } else if value >= MB {
        format!("{:.0} MB", value / MB)
    } else if value >= KB {
        format!("{:.0} KB", value / KB)
    } else {
        format!("{bytes} B")
    }
}

fn clip_meta_line(view: &ClipView) -> String {
    let mut parts = Vec::new();
    if let Some(date) = format_clip_date(&view.meta.created_at) {
        parts.push(date);
    }
    if view.meta.width > 0 && view.meta.height > 0 {
        parts.push(format!("{}x{}", view.meta.width, view.meta.height));
    }
    if !view.active_path.is_empty() {
        if let Ok(metadata) = std::fs::metadata(&view.active_path) {
            if metadata.len() > 0 {
                parts.push(format_file_size(metadata.len()));
            }
        }
    }
    parts.join(" · ")
}

fn clip_header_meta(view: &ClipView) -> String {
    let mut parts = Vec::new();
    let meta = clip_meta_line(view);
    if !meta.is_empty() {
        parts.push(meta);
    }
    if !view.meta.tracks.is_empty() {
        parts.push(format!("tracks: {}", view.meta.tracks.join(", ")));
    }
    parts.join(" · ")
}

fn clip_tagline(meta: &ClipMeta) -> (String, bool) {
    let tagged = !meta.game.trim().is_empty();
    let mut text = if tagged {
        meta.game.trim().to_string()
    } else {
        "Untagged".to_string()
    };
    if !meta.tags.is_empty() {
        text.push_str(" · #");
        text.push_str(&meta.tags.join(" #"));
    }
    (text, tagged)
}

fn format_duration_badge(seconds: f64) -> String {
    let rounded = seconds.max(0.0).round() as i64;
    if rounded >= 60 {
        format!("{}:{:02}", rounded / 60, rounded % 60)
    } else {
        format!("{rounded}s")
    }
}

fn format_playback_time(seconds: f64) -> String {
    let whole = if seconds.is_finite() {
        seconds.max(0.0).floor() as i64
    } else {
        0
    };
    format!("{}:{:02}", whole / 60, whole % 60)
}

fn parse_s3_setup_error(err: &str) -> Option<Vec<String>> {
    if err.contains("invalid S3 endpoint") {
        return Some(vec!["Endpoint URL".to_string()]);
    }
    let marker = "S3 share settings missing:";
    let start = err.find(marker)? + marker.len();
    let tail = err[start..].split('.').next().unwrap_or("").trim();
    let fields: Vec<String> = tail
        .split(',')
        .map(str::trim)
        .filter(|field| !field.is_empty())
        .map(|field| match field {
            "endpoint" => "Endpoint URL".to_string(),
            "bucket" => "Bucket".to_string(),
            "access key" => "Access key".to_string(),
            "secret key" => "Secret key".to_string(),
            "public base URL" => "Public base URL".to_string(),
            other => other.to_string(),
        })
        .collect();
    if fields.is_empty() {
        None
    } else {
        Some(fields)
    }
}

fn preview_dimensions(width: i32, height: i32) -> Option<(u32, u32)> {
    if width <= 0 || height <= 0 {
        return None;
    }
    const MAX_WIDTH: f64 = 1280.0;
    const MAX_HEIGHT: f64 = 720.0;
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
        self.handle_viewer_keys(&ctx);
        // Keep the 1 Hz poll and playhead/timeline reflections alive.
        ctx.request_repaint_after(Duration::from_millis(100));

        egui::Panel::top("clip-header").show(ui, |ui| {
            self.header(ui);
        });
        match self.page {
            Page::Clips => {
                self.clips_page(ui, &ctx);
                self.viewer_modal(&ctx);
            }
            Page::Settings => self.settings_page(ui),
        }
        self.delete_dialog(&ctx);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_clip_id_clamps_at_ends() {
        let ids = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        assert_eq!(step_clip_id(&ids, "b", -1).as_deref(), Some("a"));
        assert_eq!(step_clip_id(&ids, "b", 1).as_deref(), Some("c"));
        assert_eq!(step_clip_id(&ids, "a", -1), None);
        assert_eq!(step_clip_id(&ids, "c", 1), None);
        assert_eq!(step_clip_id(&ids, "missing", 1), None);
    }

    #[test]
    fn fit_size_preserves_aspect_inside_bounds() {
        let (w, h) = fit_size(1000.0, 400.0, 16.0 / 9.0);
        assert!(w <= 1000.0 + 0.01 && h <= 400.0 + 0.01);
        assert!((w / h - 16.0 / 9.0).abs() < 0.01);
        let (w, h) = fit_size(400.0, 800.0, 1.0);
        assert_eq!((w, h), (400.0, 400.0));
    }

    #[test]
    fn viewer_layout_keeps_video_dominant() {
        let closed = viewer_heights(688.0, false);
        assert!(closed.tool_h == 0.0);
        assert!(closed.stage_h > 500.0);
        let open = viewer_heights(688.0, true);
        assert!(open.tool_h >= 120.0);
        assert!(open.stage_h > open.tool_h);
    }

    #[test]
    fn parses_s3_setup_errors() {
        let err = "dbus: org.freedesktop.DBus.Error.Failed: S3 share settings missing: endpoint, bucket, access key, secret key, public base URL";
        let fields = parse_s3_setup_error(err).unwrap();
        assert_eq!(
            fields,
            vec![
                "Endpoint URL",
                "Bucket",
                "Access key",
                "Secret key",
                "Public base URL"
            ]
        );
        assert_eq!(parse_s3_setup_error("network down"), None);
    }

    #[test]
    fn duration_and_size_formatting() {
        assert_eq!(format_duration_badge(19.4), "19s");
        assert_eq!(format_duration_badge(61.2), "1:01");
        assert_eq!(format_playback_time(61.9), "1:01");
        assert_eq!(format_file_size(82 * 1024 * 1024), "82 MB");
    }
}
