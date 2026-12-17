use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};

use fastframe_tray::{Config as TrayConfig, Event, IconColour, MenuItem, Tray};
use image::imageops::FilterType;

const IDLE_PNG: &[u8] = include_bytes!("../assets/icon-idle.png");
const IDLE_SYMBOLIC_PNG: &[u8] = include_bytes!("../assets/icon-idle-symbolic.png");
const RECORDING_PNG: &[u8] = include_bytes!("../assets/icon-recording.png");

fn render_icon(png: &[u8], size: usize) -> Vec<u8> {
    let decoded = image::load_from_memory(png)
        .expect("embedded tray icon is a valid PNG")
        .to_rgba8();
    let resized = image::imageops::resize(&decoded, size as u32, size as u32, FilterType::Triangle);
    resized.into_raw()
}

fn draw_idle(size: usize) -> Vec<u8> {
    render_icon(IDLE_PNG, size)
}

fn draw_idle_symbolic(size: usize) -> Vec<u8> {
    render_icon(IDLE_SYMBOLIC_PNG, size)
}

fn draw_recording(size: usize) -> Vec<u8> {
    render_icon(RECORDING_PNG, size)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    Open,
    Save,
    Quit,
}

/// StatusNotifierItem wrapper with Clip's menu and icon states.
pub struct ClipTray {
    traw: Tray,
    healthy: Option<bool>,
    saving: Option<bool>,
    detail: Option<String>,
}

impl std::fmt::Debug for ClipTray {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClipTray").finish_non_exhaustive()
    }
}

impl ClipTray {
    pub fn spawn(wake: impl Fn() + Send + Sync + 'static) -> Option<Self> {
        let config = TrayConfig {
            id: "clip",
            title: "Clip".to_string(),
            icon: draw_idle,
            template_icon: None,
            themed_icon: false,
            menu: vec![
                MenuItem::action("open", "Open Clip"),
                MenuItem::action("save", "Save clip now"),
                MenuItem::action("status", "Starting recorder...").enabled(false),
                MenuItem::Separator,
                MenuItem::action("quit", "Quit"),
            ],
        };
        let mut traw = Tray::spawn(config, wake)?;
        traw.set_icon_colour(IconColour::Original);
        Some(Self {
            traw,
            healthy: None,
            saving: None,
            detail: None,
        })
    }

    pub fn is_shown(&self) -> bool {
        self.traw.is_shown()
    }

    pub fn events(&self) -> Vec<TrayAction> {
        let mut out = Vec::new();
        for event in self.traw.events() {
            match event {
                Event::Toggle | Event::Show => out.push(TrayAction::Open),
                Event::Menu("open") => out.push(TrayAction::Open),
                Event::Menu("save") => out.push(TrayAction::Save),
                Event::Menu("quit") => out.push(TrayAction::Quit),
                _ => {}
            }
        }
        out
    }

    pub fn set_state(&mut self, healthy: bool, saving: bool, detail: &str) {
        let changed = self.healthy != Some(healthy)
            || self.saving != Some(saving)
            || self.detail.as_deref() != Some(detail);
        if !changed {
            return;
        }
        if self.healthy != Some(healthy) || self.saving != Some(saving) {
            if healthy && !saving {
                self.traw.set_icon(draw_recording, None);
            } else if crate::desktop::is_gnome() {
                self.traw.set_icon(draw_idle, None);
            } else {
                self.traw.set_icon(draw_idle_symbolic, None);
            }
        }
        self.traw.set_enabled("save", !saving);
        self.traw.set_label("status", detail);
        self.traw.set_tooltip(format!("Clip\n{detail}"));
        self.healthy = Some(healthy);
        self.saving = Some(saving);
        self.detail = Some(detail.to_string());
    }
}

/// Simple hotkey callback storage used by the watcher.
pub type PressCallback = Arc<dyn Fn() + Send + Sync>;

#[cfg(target_os = "linux")]
mod imp {
    use super::*;
    use nix::fcntl::{OFlag, open};
    use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
    use nix::sys::stat::Mode;
    use std::collections::HashMap;
    use std::os::fd::{AsFd, OwnedFd};
    use std::path::PathBuf;
    use std::time::Duration;

    const EV_KEY: u16 = 1;
    const KEY_PRESS: i32 = 1;
    const EVENT_SIZE: usize = 24;

    pub struct HotkeyWatcher {
        key: u16,
        on_press: PressCallback,
        logf: Arc<dyn Fn(String) + Send + Sync>,
        cancel: Arc<AtomicBool>,
        thread: Option<JoinHandle<()>>,
    }

    impl HotkeyWatcher {
        pub fn new(
            key_name: &str,
            on_press: PressCallback,
            logf: Arc<dyn Fn(String) + Send + Sync>,
        ) -> Result<Self, String> {
            let key = clip_core::key_code(key_name)
                .ok_or_else(|| format!("unsupported hotkey {key_name:?}"))?;
            Ok(Self {
                key,
                on_press,
                logf,
                cancel: Arc::new(AtomicBool::new(false)),
                thread: None,
            })
        }

        pub fn start(&mut self) {
            if self.thread.is_some() {
                return;
            }
            let key = self.key;
            let on_press = Arc::clone(&self.on_press);
            let logf = Arc::clone(&self.logf);
            let cancel = Arc::clone(&self.cancel);
            self.thread = Some(thread::spawn(move || {
                run_watcher(key, on_press, logf, cancel);
            }));
        }

        pub fn stop(&mut self) {
            self.cancel.store(true, Ordering::Relaxed);
            if let Some(handle) = self.thread.take() {
                let _ = handle.join();
            }
        }
    }

    fn run_watcher(
        key: u16,
        on_press: PressCallback,
        logf: Arc<dyn Fn(String) + Send + Sync>,
        cancel: Arc<AtomicBool>,
    ) {
        let mut active: HashMap<PathBuf, JoinHandle<()>> = HashMap::new();
        let mut warned_permission = false;
        let mut scan = || {
            let mut opened = Vec::new();
            if let Ok(entries) = std::fs::read_dir("/dev/input") {
                for entry in entries.flatten() {
                    let name = entry.file_name();
                    let name = name.to_string_lossy();
                    if name.starts_with("event") {
                        opened.push(entry.path());
                    }
                }
            }
            opened.sort();
            for dev in opened {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                if active.contains_key(&dev) {
                    continue;
                }
                match open(&dev, OFlag::O_RDONLY | OFlag::O_CLOEXEC, Mode::empty()) {
                    Ok(fd) => {
                        let cb = Arc::clone(&on_press);
                        let logf = Arc::clone(&logf);
                        let cancel = Arc::clone(&cancel);
                        let path = dev.clone();
                        let handle = thread::spawn(move || {
                            read_device(path, fd, key, cb, logf, cancel);
                        });
                        active.insert(dev, handle);
                    }
                    Err(nix::errno::Errno::EACCES) => {
                        if !warned_permission {
                            warned_permission = true;
                            logf(format!(
                                "hotkey: cannot read {}: permission denied (add user to input group)",
                                dev.display()
                            ));
                        }
                    }
                    Err(_) => {}
                }
            }
            active.retain(|_, handle| !handle.is_finished());
        };
        scan();
        while !cancel.load(Ordering::Relaxed) {
            let mut slept = 0;
            while slept < 5000 && !cancel.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(100));
                slept += 100;
            }
            scan();
        }
        for (_, handle) in active.drain() {
            let _ = handle.join();
        }
    }

    fn read_device(
        path: PathBuf,
        fd: OwnedFd,
        key: u16,
        on_press: PressCallback,
        logf: Arc<dyn Fn(String) + Send + Sync>,
        cancel: Arc<AtomicBool>,
    ) {
        let mut buf = [0u8; EVENT_SIZE * 16];
        loop {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let mut fds = [PollFd::new(fd.as_fd(), PollFlags::POLLIN)];
            match poll(&mut fds, PollTimeout::from(500u16)) {
                Ok(0) => continue,
                Ok(_) => {}
                Err(nix::errno::Errno::EINTR) => continue,
                Err(_) => break,
            }
            let revents = fds[0].revents().unwrap_or(PollFlags::empty());
            if revents.contains(PollFlags::POLLERR)
                || revents.contains(PollFlags::POLLHUP)
                || revents.contains(PollFlags::POLLNVAL)
            {
                logf(format!("hotkey: device {} went away", path.display()));
                break;
            }
            if !revents.contains(PollFlags::POLLIN) {
                continue;
            }
            let n = match nix::unistd::read(&fd, &mut buf) {
                Ok(n) => n,
                Err(nix::errno::Errno::EAGAIN) | Err(nix::errno::Errno::EINTR) => continue,
                Err(_) => break,
            };
            let mut offset = 0;
            while offset + EVENT_SIZE <= n {
                let ev_type = u16::from_le_bytes([buf[offset + 16], buf[offset + 17]]);
                let ev_code = u16::from_le_bytes([buf[offset + 18], buf[offset + 19]]);
                let ev_value = i32::from_le_bytes([
                    buf[offset + 20],
                    buf[offset + 21],
                    buf[offset + 22],
                    buf[offset + 23],
                ]);
                if ev_type == EV_KEY && ev_code == key && ev_value == KEY_PRESS {
                    let cb = Arc::clone(&on_press);
                    thread::spawn(move || cb());
                }
                offset += EVENT_SIZE;
            }
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod imp {
    use super::*;

    pub struct HotkeyWatcher;

    impl HotkeyWatcher {
        pub fn new(
            _key_name: &str,
            _on_press: PressCallback,
            _logf: Arc<dyn Fn(String) + Send + Sync>,
        ) -> Result<Self, String> {
            Err("hotkeys are not implemented on this platform yet".to_string())
        }

        pub fn start(&mut self) {}

        pub fn stop(&mut self) {}
    }
}

pub use imp::HotkeyWatcher;
