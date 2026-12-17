use outtakes_core::Config;
use serde::{Deserialize, Serialize};

/// Daemon snapshot shown in the tray and UI.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Status {
    #[serde(default)]
    pub healthy: bool,
    #[serde(default)]
    pub recording: bool,
    #[serde(default)]
    pub saving: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub error: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub last_clip_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub last_clip_error: String,
    #[serde(default)]
    pub clip_dir: String,
    #[serde(default)]
    pub hotkey: String,
    #[serde(default)]
    pub tray: bool,
    #[serde(default)]
    pub version: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct AudioDevice {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SettingsView {
    pub config: Config,
    #[serde(default)]
    pub s3_access_key: String,
    #[serde(default)]
    pub s3_secret_key: String,
    #[serde(default)]
    pub audio_devices: Vec<AudioDevice>,
    #[serde(default)]
    pub app_streams: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SettingsUpdate {
    pub config: Config,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub s3_access_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub s3_secret_key: Option<String>,
}
