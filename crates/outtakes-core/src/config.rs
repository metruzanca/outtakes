use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::games::{CustomGame, normalize_custom_game};

fn default_fps() -> i32 {
    60
}
fn default_buffer_seconds() -> i32 {
    120
}
fn default_clip_seconds() -> i32 {
    30
}
fn default_display() -> String {
    "screen".to_string()
}
fn default_hotkey() -> String {
    "F9".to_string()
}
fn default_output_dir() -> String {
    default_clips_dir().to_string_lossy().into_owned()
}
fn default_region() -> String {
    "us-east-1".to_string()
}
fn default_discord_app() -> String {
    "discord".to_string()
}
fn default_true() -> bool {
    true
}
fn default_sound_volume() -> f64 {
    0.8
}
fn default_exclusions() -> Vec<String> {
    DEFAULT_EXCLUSIONS.iter().map(|s| s.to_string()).collect()
}

pub const DEFAULT_EXCLUSIONS: &[&str] = &[
    "discord",
    "spotify",
    "brave",
    "chromium",
    "chrome",
    "google-chrome",
    "firefox",
    "firefox-esr",
    "zen",
    "vivaldi",
    "opera",
    "microsoft-edge",
    "webrtc voiceengine",
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Config {
    #[serde(default)]
    pub recording: RecordingConfig,
    #[serde(default)]
    pub hotkey: HotkeyConfig,
    #[serde(default)]
    pub output: OutputConfig,
    #[serde(default)]
    pub audio: AudioConfig,
    #[serde(default)]
    pub share: ShareConfig,
    #[serde(default)]
    pub sound: SoundConfig,
    #[serde(default)]
    pub games: GamesConfig,
    #[serde(default)]
    pub autostart: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct RecordingConfig {
    #[serde(default = "default_fps")]
    pub fps: i32,
    #[serde(default = "default_buffer_seconds")]
    pub buffer_seconds: i32,
    #[serde(default = "default_clip_seconds")]
    pub clip_seconds: i32,
    #[serde(default = "default_display")]
    pub display: String,
}

impl Default for RecordingConfig {
    fn default() -> Self {
        Self {
            fps: default_fps(),
            buffer_seconds: default_buffer_seconds(),
            clip_seconds: default_clip_seconds(),
            display: default_display(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct HotkeyConfig {
    #[serde(default = "default_hotkey")]
    pub key: String,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            key: default_hotkey(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct OutputConfig {
    #[serde(default = "default_output_dir")]
    pub directory: String,
}

impl Default for OutputConfig {
    fn default() -> Self {
        Self {
            directory: default_output_dir(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct AudioConfig {
    #[serde(default = "default_true")]
    pub mic_enabled: bool,
    #[serde(default)]
    pub mic_device: String,
    #[serde(default = "default_true")]
    pub game_enabled: bool,
    #[serde(default = "default_exclusions")]
    pub exclusions: Vec<String>,
    #[serde(default = "default_true")]
    pub discord_enabled: bool,
    #[serde(default = "default_discord_app")]
    pub discord_app: String,
    #[serde(default)]
    pub extra_tracks: Vec<ExtraTrack>,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            mic_enabled: true,
            mic_device: String::new(),
            game_enabled: true,
            exclusions: default_exclusions(),
            discord_enabled: true,
            discord_app: default_discord_app(),
            extra_tracks: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ExtraTrack {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub app: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct ShareConfig {
    #[serde(default)]
    pub s3: S3Config,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct S3Config {
    #[serde(default)]
    pub endpoint: String,
    #[serde(default = "default_region")]
    pub region: String,
    #[serde(default)]
    pub bucket: String,
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub public_base_url: String,
    #[serde(default = "default_true")]
    pub path_style: bool,
}

impl Default for S3Config {
    fn default() -> Self {
        Self {
            endpoint: String::new(),
            region: default_region(),
            bucket: String::new(),
            prefix: String::new(),
            public_base_url: String::new(),
            path_style: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SoundConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_sound_volume")]
    pub volume: f64,
}

impl Default for SoundConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            volume: default_sound_volume(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct GamesConfig {
    #[serde(default)]
    pub custom: Vec<CustomGame>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct Secrets {
    #[serde(default)]
    pub s3_access_key: String,
    #[serde(default)]
    pub s3_secret_key: String,
}

impl Default for Config {
    fn default() -> Self {
        Self::default_config()
    }
}

impl Config {
    pub fn default_config() -> Self {
        Self {
            recording: RecordingConfig::default(),
            hotkey: HotkeyConfig::default(),
            output: OutputConfig::default(),
            audio: AudioConfig::default(),
            share: ShareConfig::default(),
            sound: SoundConfig::default(),
            games: GamesConfig::default(),
            autostart: false,
        }
    }

    /// Clamp numeric fields, fill empty required fields, and clean up audio names.
    pub fn normalize(&mut self) {
        let r = &mut self.recording;
        if r.fps < 1 {
            r.fps = 60;
        }
        if r.fps > 240 {
            r.fps = 240;
        }
        if r.buffer_seconds < 1 {
            r.buffer_seconds = 120;
        }
        if r.buffer_seconds > 600 {
            r.buffer_seconds = 600;
        }
        if r.clip_seconds < 1 {
            r.clip_seconds = 30;
        }
        if r.clip_seconds > r.buffer_seconds {
            r.clip_seconds = r.buffer_seconds;
        }
        if r.display.trim().is_empty() {
            r.display = "screen".to_string();
        }
        self.hotkey.key = crate::NormalizeKeyName(&self.hotkey.key);
        if self.hotkey.key.is_empty() {
            self.hotkey.key = "F9".to_string();
        }
        if self.output.directory.trim().is_empty() {
            self.output.directory = default_clips_dir().to_string_lossy().into_owned();
        }
        self.output.directory = expand_path(&self.output.directory);
        if self.audio.discord_app.trim().is_empty() {
            self.audio.discord_app = "discord".to_string();
        }
        self.audio.discord_app = sanitize_app_name(&self.audio.discord_app);
        self.audio.exclusions = normalize_names(&self.audio.exclusions);
        for extra in &mut self.audio.extra_tracks {
            extra.name = extra.name.trim().to_string();
            extra.app = sanitize_app_name(&extra.app);
        }
        if self.share.s3.region.is_empty() {
            self.share.s3.region = "us-east-1".to_string();
        }
        self.share.s3.endpoint = self.share.s3.endpoint.trim().to_string();
        self.share.s3.bucket = self.share.s3.bucket.trim().to_string();
        self.share.s3.prefix = self.share.s3.prefix.trim().trim_matches('/').to_string();
        self.share.s3.public_base_url = normalize_public_base_url(&self.share.s3.public_base_url);
        self.sound.volume = self.sound.volume.clamp(0.0, 1.0);
        for game in &mut self.games.custom {
            *game = normalize_custom_game(game.clone());
        }
    }
}

/// Trims a public base URL and gives it an explicit scheme so pasted links work.
pub(crate) fn normalize_public_base_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.starts_with("//") {
        format!("https:{trimmed}")
    } else if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    }
}

pub fn normalize_names(names: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for raw in names {
        let mut name = raw.trim().to_string();
        if let Some(rest) = name.strip_prefix("app:") {
            name = rest.to_string();
        }
        if let Some(rest) = name.strip_prefix("app-inverse:") {
            name = rest.to_string();
        }
        if name.is_empty() {
            continue;
        }
        let key = name.to_lowercase();
        if !seen.insert(key) {
            continue;
        }
        out.push(name);
    }
    out
}

/// Strip GSR's app: prefix so settings accept either form.
pub fn sanitize_app_name(app: &str) -> String {
    let mut name = app.trim();
    if let Some(rest) = name.strip_prefix("app:") {
        name = rest;
    }
    if let Some(rest) = name.strip_prefix("app-inverse:") {
        name = rest;
    }
    name.trim().to_string()
}

pub fn config_dir() -> Result<PathBuf, String> {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(xdg).join("outtakes"));
    }
    let home = std::env::var_os("HOME").ok_or_else(|| "HOME is not set".to_string())?;
    Ok(PathBuf::from(home).join(".config").join("outtakes"))
}

pub fn config_path() -> Result<PathBuf, String> {
    Ok(config_dir()?.join("config.json"))
}

pub fn secrets_path() -> Result<PathBuf, String> {
    Ok(config_dir()?.join("secrets.json"))
}

fn legacy_config_dir() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(xdg).join("clip"));
    }
    std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config").join("clip"))
}

pub fn cache_dir() -> Result<PathBuf, String> {
    if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(xdg).join("outtakes"));
    }
    let home = std::env::var_os("HOME").ok_or_else(|| "HOME is not set".to_string())?;
    Ok(PathBuf::from(home).join(".cache").join("outtakes"))
}

fn legacy_cache_dir() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(xdg).join("clip"));
    }
    std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache").join("clip"))
}

fn copy_missing_tree(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let dest = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_missing_tree(&entry.path(), &dest)?;
        } else if file_type.is_file() && !dest.exists() {
            std::fs::copy(entry.path(), &dest)?;
        }
    }
    Ok(())
}

/// Copies cached files missing from the new cache directory out of the legacy clip cache.
pub fn migrate_legacy_cache(target: &Path) -> std::io::Result<()> {
    let Some(legacy) = legacy_cache_dir() else {
        return Ok(());
    };
    if legacy == target || !legacy.is_dir() {
        return Ok(());
    }
    copy_missing_tree(&legacy, target)
}

pub fn default_clips_dir() -> PathBuf {
    match std::env::var_os("HOME") {
        Some(home) if !home.is_empty() => PathBuf::from(home).join("Videos").join("Outtakes"),
        _ => PathBuf::from(".").join("Videos").join("Outtakes"),
    }
}

pub fn expand_path(path: &str) -> String {
    let mut path = path.trim().to_string();
    if path == "~" || path.starts_with("~/") {
        if let Some(home) = std::env::var_os("HOME") {
            let home = PathBuf::from(home);
            if path == "~" {
                path = home.to_string_lossy().into_owned();
            } else {
                path = home.join(&path[2..]).to_string_lossy().into_owned();
            }
        }
    }
    if let Ok(abs) = std::path::absolute(Path::new(&path)) {
        return abs.to_string_lossy().into_owned();
    }
    path
}

pub fn load_config() -> Result<Config, String> {
    let path = config_path()?;
    let read_path = if path.exists() {
        path
    } else {
        match legacy_config_dir() {
            Some(legacy) => {
                let legacy_file = legacy.join("config.json");
                if legacy_file.exists() {
                    legacy_file
                } else {
                    path
                }
            }
            None => path,
        }
    };
    match std::fs::read_to_string(&read_path) {
        Ok(data) => {
            let mut cfg: Config = serde_json::from_str(&data).map_err(|e| e.to_string())?;
            cfg.normalize();
            Ok(cfg)
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let mut cfg = Config::default_config();
            cfg.normalize();
            Ok(cfg)
        }
        Err(err) => Err(err.to_string()),
    }
}

pub fn save_config(cfg: &Config) -> Result<(), String> {
    let mut cfg = cfg.clone();
    cfg.normalize();
    let path = config_path()?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut data = serde_json::to_vec_pretty(&cfg).map_err(|e| e.to_string())?;
    data.push(b'\n');
    std::fs::write(&path, data).map_err(|e| e.to_string())
}

pub fn load_secrets() -> Result<Secrets, String> {
    let path = secrets_path()?;
    let read_path = if path.exists() {
        path
    } else {
        match legacy_config_dir() {
            Some(legacy) => {
                let legacy_file = legacy.join("secrets.json");
                if legacy_file.exists() {
                    legacy_file
                } else {
                    path
                }
            }
            None => path,
        }
    };
    match std::fs::read_to_string(&read_path) {
        Ok(data) => serde_json::from_str(&data).map_err(|e| e.to_string()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Secrets::default()),
        Err(err) => Err(err.to_string()),
    }
}

pub fn save_secrets(secrets: &Secrets) -> Result<(), String> {
    let path = secrets_path()?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut data = serde_json::to_vec_pretty(secrets).map_err(|e| e.to_string())?;
    data.push(b'\n');
    std::fs::write(&path, data).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_base_url_gets_an_explicit_scheme() {
        assert_eq!(
            normalize_public_base_url("outtakes.zanca.dev/"),
            "https://outtakes.zanca.dev"
        );
        assert_eq!(
            normalize_public_base_url("http://localhost:8080/"),
            "http://localhost:8080"
        );
        assert_eq!(
            normalize_public_base_url("//cdn.example.com"),
            "https://cdn.example.com"
        );
        assert_eq!(normalize_public_base_url("  "), "");
    }

    #[test]
    fn copy_missing_tree_preserves_existing_files() {
        let root = std::env::temp_dir().join(format!("outtakes-cache-test-{}", std::process::id()));
        let old = root.join("old");
        let new = root.join("new");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(old.join("thumbs")).unwrap();
        std::fs::write(old.join("thumbs/a.jpg"), b"old-a").unwrap();
        std::fs::write(old.join("thumbs/b.jpg"), b"old-b").unwrap();
        std::fs::create_dir_all(new.join("thumbs")).unwrap();
        std::fs::write(new.join("thumbs/a.jpg"), b"new-a").unwrap();

        copy_missing_tree(&old, &new).unwrap();

        assert_eq!(std::fs::read(new.join("thumbs/a.jpg")).unwrap(), b"new-a");
        assert_eq!(std::fs::read(new.join("thumbs/b.jpg")).unwrap(), b"old-b");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
