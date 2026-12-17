use std::path::Path;

use outtakes_core::{Host, IDLE_ICON_NAME, IDLE_SYMBOLIC_ICON_NAME};

const DESKTOP_ENV_KEYS: &[&str] = &[
    "XDG_CURRENT_DESKTOP",
    "XDG_SESSION_DESKTOP",
    "DESKTOP_SESSION",
];

pub fn session_desktop() -> String {
    for key in DESKTOP_ENV_KEYS {
        if let Ok(value) = std::env::var(key) {
            if !value.is_empty() {
                return value;
            }
        }
    }
    String::new()
}

pub fn is_gnome() -> bool {
    session_desktop()
        .split([':', ';'])
        .any(|name| name.to_lowercase().starts_with("gnome"))
}

/// Picks the idle tray icon name for desktops that recolor symbolic icons.
pub fn idle_tray_icon_name() -> &'static str {
    let desktop = session_desktop();
    if desktop.is_empty() || is_gnome() {
        IDLE_ICON_NAME
    } else {
        IDLE_SYMBOLIC_ICON_NAME
    }
}

/// Opens the clip folder in the host file manager.
pub fn reveal_directory(host: &dyn Host, dir: &Path) -> Result<(), String> {
    let args = vec![dir.to_string_lossy().into_owned()];
    let mut cmd = host.command("xdg-open", &args, false);
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}
