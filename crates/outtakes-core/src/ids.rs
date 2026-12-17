use std::path::PathBuf;

pub const APP_ID: &str = "io.github.metruzanca.Outtakes";
pub const VERSION: &str = "0.1.0";

pub const DAEMON_BUS_NAME: &str = "io.github.metruzanca.Outtakes.Daemon";
pub const DAEMON_PATH: &str = "/io/github/metruzanca/Outtakes/Daemon";
pub const DAEMON_IFACE: &str = "io.github.metruzanca.Outtakes.Daemon";

pub const IDLE_ICON_NAME: &str = "io.github.metruzanca.Outtakes-white";
pub const IDLE_SYMBOLIC_ICON_NAME: &str = "io.github.metruzanca.Outtakes-symbolic";
pub const RECORDING_ICON_NAME: &str = "io.github.metruzanca.Outtakes-recording";

pub fn daemon_binary_path() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join("outtakesd");
            if candidate.exists() {
                return candidate;
            }
        }
    }
    PathBuf::from("outtakesd")
}

pub fn ui_binary_path() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join("outtakes");
            if candidate.exists() {
                return candidate;
            }
        }
    }
    PathBuf::from("outtakes")
}
