use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use outtakes_core::{Config, Host, build_audio_args, summarize_stderr};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::watch;

/// Returns the hidden working directory and IPC socket for GSR.
pub fn gsr_paths(clips_dir: &Path) -> (PathBuf, PathBuf) {
    let base = clips_dir.join(".outtakes");
    (base.join("gsr"), base.join("gsr.sock"))
}

/// Builds the always-on replay buffer command arguments.
pub fn build_gsr_args(cfg: &Config, sock_path: &Path, staging_dir: &Path) -> Vec<String> {
    let mut display = cfg.recording.display.trim().to_string();
    if display.is_empty() {
        display = "screen".to_string();
    }
    let mut args = vec![
        "-w".to_string(),
        display,
        "-f".to_string(),
        cfg.recording.fps.to_string(),
        "-r".to_string(),
        cfg.recording.buffer_seconds.to_string(),
        "-c".to_string(),
        "mp4".to_string(),
    ];
    let audio_args = build_audio_args(&cfg.audio);
    if !audio_args.is_empty() {
        args.push("-ac".to_string());
        args.push("aac".to_string());
        args.extend(audio_args);
    }
    args.push("-ipc".to_string());
    args.push(sock_path.to_string_lossy().into_owned());
    args.push("-o".to_string());
    args.push(staging_dir.to_string_lossy().into_owned());
    args
}

pub struct GSRProcess {
    host: Arc<dyn Host>,
    pid: u32,
    sock_path: PathBuf,
    staging_dir: PathBuf,
    done_tx: watch::Sender<bool>,
    tail: Arc<std::sync::Mutex<Vec<String>>>,
    logf: Arc<dyn Fn(String) + Send + Sync>,
    stopped: AtomicBool,
}

impl std::fmt::Debug for GSRProcess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GSRProcess")
            .field("pid", &self.pid)
            .field("sock_path", &self.sock_path)
            .finish()
    }
}

impl GSRProcess {
    pub async fn start(
        host: Arc<dyn Host>,
        cfg: &Config,
        logf: Arc<dyn Fn(String) + Send + Sync>,
    ) -> Result<Arc<Self>, String> {
        let clips_dir = PathBuf::from(&cfg.output.directory);
        std::fs::create_dir_all(&clips_dir).map_err(|e| e.to_string())?;
        let (staging_dir, sock_path) = gsr_paths(&clips_dir);
        std::fs::create_dir_all(&staging_dir).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(&sock_path);
        let args = build_gsr_args(cfg, &sock_path, &staging_dir);
        let mut cmd = host.command("gpu-screen-recorder", &args, true);
        cmd.stdout(Stdio::null()).stderr(Stdio::piped());
        #[cfg(unix)]
        {
            if !host.in_flatpak() {
                cmd.process_group(0);
            }
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("start gpu-screen-recorder: {e}"))?;
        let pid = child
            .id()
            .ok_or_else(|| "gpu-screen-recorder has no pid".to_string())?;
        let stderr = child.stderr.take();
        let (done_tx, done_rx) = watch::channel(false);
        let tail = Arc::new(std::sync::Mutex::new(Vec::new()));
        let tail_reader = Arc::clone(&tail);
        let logf_reader = Arc::clone(&logf);
        if let Some(stderr) = stderr {
            tokio::spawn(async move {
                let mut reader = BufReader::new(stderr);
                let mut buf = Vec::new();
                loop {
                    buf.clear();
                    match reader.read_until(b'\n', &mut buf).await {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            let line = String::from_utf8_lossy(&buf).trim().to_string();
                            if line.is_empty() {
                                continue;
                            }
                            if let Ok(mut tail) = tail_reader.lock() {
                                tail.push(line.clone());
                                if tail.len() > 20 {
                                    let drain = tail.len() - 20;
                                    tail.drain(0..drain);
                                }
                            }
                            let lowered = line.to_lowercase();
                            if lowered.contains("error")
                                || lowered.contains("failed")
                                || lowered.contains("not found")
                                || lowered.contains("unable")
                                || lowered.contains("invalid")
                            {
                                logf_reader(format!("gsr: {line}"));
                            }
                        }
                    }
                }
            });
        }
        let tail_wait = Arc::clone(&tail);
        let done_tx_wait = done_tx.clone();
        tokio::spawn(async move {
            let status = child.wait().await;
            let mut tail = tail_wait.lock().map(|t| t.clone()).unwrap_or_default();
            let detail = if status.is_ok() {
                "gpu-screen-recorder exited".to_string()
            } else if let Ok(err) = status {
                format!("gpu-screen-recorder exited: {err}")
            } else {
                "gpu-screen-recorder exited unexpectedly".to_string()
            };
            if !tail.is_empty() {
                tail.drain(0..tail.len().saturating_sub(5));
                if !tail.is_empty() {
                    let _ = detail;
                }
            }
            let _ = done_tx_wait.send(true);
        });
        let proc = Arc::new(Self {
            host: Arc::clone(&host),
            pid,
            sock_path,
            staging_dir,
            done_tx,
            tail,
            logf,
            stopped: AtomicBool::new(false),
        });
        // Wait briefly to catch immediate startup failure.
        let mut rx = done_rx.clone();
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(1)) => Ok(proc),
            _ = rx.wait_for(|v| *v) => {
                let detail = proc.last_output();
                if detail.is_empty() {
                    Err("gpu-screen-recorder exited during startup".to_string())
                } else {
                    Err(format!("gpu-screen-recorder exited during startup: {detail}"))
                }
            }
        }
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    pub fn done_receiver(&self) -> watch::Receiver<bool> {
        self.done_tx.subscribe()
    }

    pub fn last_output(&self) -> String {
        self.tail.lock().map(|t| t.join("\n")).unwrap_or_default()
    }

    pub async fn wait_done(&self) {
        let mut rx = self.done_tx.subscribe();
        let _ = rx.wait_for(|v| *v).await;
    }

    /// Stops GSR and its helper processes, escalating to SIGKILL.
    pub async fn stop(&self) {
        if self.stopped.swap(true, Ordering::SeqCst) {
            return;
        }
        let send = |sig: i32| {
            let pid = self.pid as i32;
            #[cfg(target_os = "linux")]
            {
                use nix::sys::signal::{Signal, kill, killpg};
                use nix::unistd::Pid;
                let signal = if sig == 15 {
                    Signal::SIGTERM
                } else {
                    Signal::SIGKILL
                };
                if !self.host.in_flatpak() {
                    let _ = killpg(Pid::from_raw(pid), signal);
                }
                let _ = kill(Pid::from_raw(pid), signal);
            }
            #[cfg(not(target_os = "linux"))]
            {
                let _ = (pid, sig);
            }
        };
        send(15);
        let mut rx = self.done_tx.subscribe();
        if tokio::time::timeout(Duration::from_secs(3), rx.wait_for(|v| *v))
            .await
            .is_ok()
        {
            return;
        }
        send(9);
        let _ = tokio::time::timeout(Duration::from_secs(2), rx.wait_for(|v| *v)).await;
        if let Ok(mut tail) = self.tail.lock() {
            tail.clear();
        }
        let _ = &self.logf;
    }

    /// Asks GSR over its IPC socket to save the last seconds and returns the path.
    pub async fn save_clip(&self, seconds: i32) -> Result<PathBuf, String> {
        let seconds = if seconds <= 0 { 30 } else { seconds };
        let before = media_files_in(&self.staging_dir);
        let args = vec![
            "-ipc".to_string(),
            self.sock_path.to_string_lossy().into_owned(),
            "save-replay".to_string(),
            seconds.to_string(),
        ];
        let output = tokio::time::timeout(
            Duration::from_secs(120),
            self.host
                .command("gsr-cli", &args, false)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output(),
        )
        .await
        .map_err(|_| "gsr-cli save-replay timed out".to_string())?
        .map_err(|e| format!("gsr-cli save-replay: {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "gsr-cli save-replay: {}: {}",
                output.status,
                summarize_stderr(&String::from_utf8_lossy(&output.stderr))
            ));
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        if let Some(path) = parse_saved_path(&stdout, &self.staging_dir) {
            return Ok(path);
        }
        if let Some(newer) = newest_new_media(&self.staging_dir, &before) {
            return Ok(newer);
        }
        Err(format!(
            "gsr-cli did not report a saved clip path (output {:?})",
            stdout.trim()
        ))
    }
}

pub fn parse_saved_path(output: &str, staging_dir: &Path) -> Option<PathBuf> {
    for raw in output.trim().lines().rev() {
        let line = raw.trim().trim_matches('"');
        if line.is_empty() {
            continue;
        }
        for raw_field in line.split_whitespace() {
            let field = raw_field.trim_matches(|c| c == '"' || c == '\'');
            if !field.to_lowercase().ends_with(".mp4") {
                continue;
            }
            let path = if Path::new(field).is_absolute() {
                PathBuf::from(field)
            } else {
                staging_dir.join(field)
            };
            if let Ok(meta) = std::fs::metadata(&path) {
                if meta.len() > 0 {
                    return Some(path);
                }
            }
        }
    }
    None
}

pub fn media_files_in(dir: &Path) -> HashSet<String> {
    let mut out = HashSet::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        if name.to_lowercase().ends_with(".mp4") {
            out.insert(name);
        }
    }
    out
}

pub fn newest_new_media(dir: &Path, before: &HashSet<String>) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    let mut best: Option<(PathBuf, std::time::SystemTime)> = None;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || before.contains(&name) {
            continue;
        }
        if !name.to_lowercase().ends_with(".mp4") {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let Ok(modified) = meta.modified() else {
            continue;
        };
        if best.as_ref().map(|(_, t)| modified > *t).unwrap_or(true) {
            best = Some((entry.path(), modified));
        }
    }
    best.map(|(p, _)| p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use outtakes_core::Config;

    #[test]
    fn builds_gsr_args_with_audio() {
        let cfg = Config::default_config();
        let args = build_gsr_args(&cfg, Path::new("/tmp/gsr.sock"), Path::new("/tmp/staging"));
        assert!(args.contains(&"-w".to_string()));
        assert!(args.contains(&"60".to_string()));
        assert!(args.contains(&"120".to_string()));
        let audio_pos = args.iter().position(|a| a == "-ac").unwrap();
        assert_eq!(args[audio_pos + 1], "aac");
        assert!(args.contains(&"-a".to_string()));
    }

    #[test]
    fn parses_saved_paths() {
        let dir = std::env::temp_dir().join(format!("clip-gsr-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("clip.mp4");
        std::fs::write(&file, b"x").unwrap();
        let parsed = parse_saved_path("saved clip clip.mp4\n", &dir).unwrap();
        assert_eq!(parsed, file);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
