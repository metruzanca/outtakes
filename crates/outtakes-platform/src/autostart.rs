use fastframe_autostart::{Autostart, Start};

use outtakes_core::APP_ID;

/// Enables or disables starting outtakesd at login.
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let autostart = Autostart::new(APP_ID, "Outtakes");
    let start = if enabled { Some(Start::Hidden) } else { None };
    autostart.set(start).map(|_| ()).map_err(|e| e.to_string())
}

/// Reads whether autostart is currently enabled through the platform.
pub fn autostart_enabled() -> bool {
    let autostart = Autostart::new(APP_ID, "Outtakes");
    autostart.state().start().is_some()
}
