use std::path::PathBuf;

pub const APP_ID: &str = "io.github.metruzanca.Clip";
pub const VERSION: &str = "0.1.0";

pub const DAEMON_BUS_NAME: &str = "io.github.metruzanca.Clip.Daemon";
pub const DAEMON_PATH: &str = "/io/github/metruzanca/Clip/Daemon";
pub const DAEMON_IFACE: &str = "io.github.metruzanca.Clip.Daemon";

pub const IDLE_ICON_NAME: &str = "io.github.metruzanca.Clip-white";
pub const IDLE_SYMBOLIC_ICON_NAME: &str = "io.github.metruzanca.Clip-symbolic";
pub const RECORDING_ICON_NAME: &str = "io.github.metruzanca.Clip-recording";

pub fn daemon_binary_path() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join("clipd");
            if candidate.exists() {
                return candidate;
            }
        }
    }
    PathBuf::from("clipd")
}

pub fn ui_binary_path() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join("clip");
            if candidate.exists() {
                return candidate;
            }
        }
    }
    PathBuf::from("clip")
}
