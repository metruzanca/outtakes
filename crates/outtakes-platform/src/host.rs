use outtakes_core::{APP_ID, Host};
use tokio::process::Command;

/// Environment variables host tools need for the graphical session and audio.
///
/// Do not forward `DBUS_SESSION_BUS_ADDRESS`: inside Flatpak it points at the
/// sandbox bus (`/run/flatpak/bus`), which host programs cannot use.
/// `flatpak-spawn --host` supplies the real host session bus.
pub const HOST_ENV_KEYS: &[&str] = &[
    "WAYLAND_DISPLAY",
    "DISPLAY",
    "XDG_RUNTIME_DIR",
    "XDG_CURRENT_DESKTOP",
    "XAUTHORITY",
];

#[derive(Clone, Copy, Debug, Default)]
pub struct FlatpakHost;

impl FlatpakHost {
    pub fn in_flatpak() -> bool {
        std::env::var("FLATPAK_ID")
            .map(|v| v == APP_ID)
            .unwrap_or(false)
    }

    pub fn host_argv(program: &str, args: &[String], watch: bool) -> Vec<String> {
        if !Self::in_flatpak() {
            let mut argv = vec![program.to_string()];
            argv.extend(args.iter().cloned());
            return argv;
        }
        let mut argv = vec!["flatpak-spawn".to_string(), "--host".to_string()];
        if watch {
            argv.push("--watch-bus".to_string());
        }
        for key in HOST_ENV_KEYS {
            if let Ok(value) = std::env::var(key) {
                if !value.is_empty() {
                    argv.push(format!("--env={key}={value}"));
                }
            }
        }
        argv.push(program.to_string());
        argv.extend(args.iter().cloned());
        argv
    }
}

impl Host for FlatpakHost {
    fn command(&self, program: &str, args: &[String], watch: bool) -> Command {
        let argv = Self::host_argv(program, args, watch);
        let mut cmd = Command::new(&argv[0]);
        cmd.args(&argv[1..]);
        cmd
    }

    fn in_flatpak(&self) -> bool {
        Self::in_flatpak()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_env_does_not_forward_the_sandbox_bus() {
        assert!(!HOST_ENV_KEYS.contains(&"DBUS_SESSION_BUS_ADDRESS"));
        assert!(HOST_ENV_KEYS.contains(&"WAYLAND_DISPLAY"));
    }
}
