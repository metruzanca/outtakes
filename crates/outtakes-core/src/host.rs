use tokio::process::Command;

/// Runs host tools directly or through flatpak-spawn when sandboxed.
pub trait Host: Send + Sync {
    fn command(&self, program: &str, args: &[String], watch: bool) -> Command;
    fn in_flatpak(&self) -> bool;
}

/// A local host with no Flatpak indirection. Used by tests and by the daemon
/// outside Flatpak.
#[derive(Clone, Copy, Debug, Default)]
pub struct LocalHost;

impl Host for LocalHost {
    fn command(&self, program: &str, args: &[String], _watch: bool) -> Command {
        let mut cmd = Command::new(program);
        cmd.args(args);
        cmd
    }

    fn in_flatpak(&self) -> bool {
        false
    }
}
