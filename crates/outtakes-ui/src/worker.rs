use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::thread::JoinHandle;
use std::time::Duration;

use outtakes_core::{ClipView, DAEMON_BUS_NAME};
use outtakes_rpc::{RpcClient, SettingsUpdate, SettingsView, Status};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug)]
pub enum ClientCommand {
    SaveClip,
    UpdateClip {
        label: &'static str,
        id: String,
        title: String,
        game: String,
        tags: String,
    },
    TrimClip {
        id: String,
        start: f64,
        end: f64,
    },
    RestoreVersion {
        id: String,
        file: String,
    },
    DeleteClip {
        id: String,
    },
    RevealClip {
        id: String,
    },
    ShareClip {
        id: String,
        preset: String,
    },
    LoadSettings,
    SaveSettings(SettingsUpdate),
    QuitDaemon,
    Shutdown,
}

#[allow(clippy::large_enum_variant)]
#[derive(Debug)]
pub enum UiEvent {
    Connection(Result<Status, String>),
    Tick(Result<Status, String>, Result<Vec<ClipView>, String>),
    Updated {
        label: &'static str,
        result: Result<ClipView, String>,
    },
    Simple {
        label: &'static str,
        result: Result<(), String>,
    },
    Settings(Result<SettingsView, String>),
    SettingsSaved(Result<(), String>),
}

pub struct Worker {
    tx: UnboundedSender<ClientCommand>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    pub fn send(&self, cmd: ClientCommand) {
        let _ = self.tx.send(cmd);
    }

    pub fn shutdown(mut self, quit_daemon: bool) {
        if quit_daemon {
            self.send(ClientCommand::QuitDaemon);
        }
        self.send(ClientCommand::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub fn spawn_worker(ctx: egui::Context, init: Option<ClipView>) -> (Worker, Receiver<UiEvent>) {
    let _ = init;
    let (cmd_tx, cmd_rx) = unbounded_channel();
    let (evt_tx, evt_rx) = std::sync::mpsc::channel();
    let thread_evt = evt_tx.clone();
    let handle = std::thread::Builder::new()
        .name("outtakes-rpc-worker".to_string())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("rpc worker runtime");
            runtime.block_on(async move {
                let mut cmd_rx = cmd_rx;
                let mut client: Option<RpcClient> = None;
                let mut tick = tokio::time::interval(Duration::from_secs(1));
                tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                loop {
                    tokio::select! {
                        _ = tick.tick() => {
                            if client.is_none() {
                                match connect_or_spawn().await {
                                    Ok(c) => {
                                        let st = c.status().await.map_err(|e| e.to_string());
                                        client = Some(c);
                                        let _ = thread_evt.send(UiEvent::Connection(st));
                                        ctx.request_repaint();
                                    }
                                    Err(err) => {
                                        let _ = thread_evt.send(UiEvent::Connection(Err(err)));
                                        ctx.request_repaint();
                                        continue;
                                    }
                                }
                            }
                            if let Some(c) = client.clone() {
                                let status = c.status().await.map_err(|e| e.to_string());
                                if status.is_err() {
                                    client = None;
                                }
                                let clips = if status.is_ok() {
                                    c.list_clips().await.map_err(|e| e.to_string())
                                } else {
                                    Err(status.as_ref().err().cloned().unwrap_or_default())
                                };
                                let _ = thread_evt.send(UiEvent::Tick(status, clips));
                                ctx.request_repaint();
                            }
                        }
                        cmd = cmd_rx.recv() => {
                            let Some(cmd) = cmd else { break; };
                            match cmd {
                                ClientCommand::Shutdown => break,
                                ClientCommand::SaveClip => {
                                    let result = match &client {
                                        Some(c) => c.save_clip().await.map_err(|e| e.to_string()),
                                        None => Err("Outtakes daemon is not connected".to_string()),
                                    };
                                    let _ = thread_evt.send(UiEvent::Simple { label: "Save clip", result });
                                    ctx.request_repaint();
                                }
                                ClientCommand::UpdateClip { label, id, title, game, tags } => {
                                    let result = match &client {
                                        Some(c) => c.update_clip(&id, &title, &game, &tags).await.map_err(|e| e.to_string()),
                                        None => Err("Outtakes daemon is not connected".to_string()),
                                    };
                                    let _ = thread_evt.send(UiEvent::Updated { label, result });
                                    ctx.request_repaint();
                                }
                                ClientCommand::TrimClip { id, start, end } => {
                                    let result = match &client {
                                        Some(c) => c.trim_clip(&id, start, end).await.map_err(|e| e.to_string()),
                                        None => Err("Outtakes daemon is not connected".to_string()),
                                    };
                                    let _ = thread_evt.send(UiEvent::Updated { label: "Trim", result });
                                    ctx.request_repaint();
                                }
                                ClientCommand::RestoreVersion { id, file } => {
                                    let result = match &client {
                                        Some(c) => c.restore_clip_version(&id, &file).await.map_err(|e| e.to_string()),
                                        None => Err("Outtakes daemon is not connected".to_string()),
                                    };
                                    let _ = thread_evt.send(UiEvent::Updated { label: "Restore version", result });
                                    ctx.request_repaint();
                                }
                                ClientCommand::DeleteClip { id } => {
                                    let result = match &client {
                                        Some(c) => c.delete_clip(&id).await.map_err(|e| e.to_string()),
                                        None => Err("Outtakes daemon is not connected".to_string()),
                                    };
                                    let _ = thread_evt.send(UiEvent::Simple { label: "Delete", result });
                                    ctx.request_repaint();
                                }
                                ClientCommand::RevealClip { id } => {
                                    let result = match &client {
                                        Some(c) => c.reveal_clip(&id).await.map_err(|e| e.to_string()),
                                        None => Err("Outtakes daemon is not connected".to_string()),
                                    };
                                    let _ = thread_evt.send(UiEvent::Simple { label: "Open folder", result });
                                    ctx.request_repaint();
                                }
                                ClientCommand::ShareClip { id, preset } => {
                                    let result = match &client {
                                        Some(c) => c.share_clip(&id, &preset).await.map_err(|e| e.to_string()),
                                        None => Err("Outtakes daemon is not connected".to_string()),
                                    };
                                    let _ = thread_evt.send(UiEvent::Simple { label: "Upload", result });
                                    ctx.request_repaint();
                                }
                                ClientCommand::LoadSettings => {
                                    let result = match &client {
                                        Some(c) => c.settings().await.map_err(|e| e.to_string()),
                                        None => Err("Outtakes daemon is not connected".to_string()),
                                    };
                                    let _ = thread_evt.send(UiEvent::Settings(result));
                                    ctx.request_repaint();
                                }
                                ClientCommand::SaveSettings(update) => {
                                    let result = match &client {
                                        Some(c) => c.set_settings(&update).await.map_err(|e| e.to_string()),
                                        None => Err("Outtakes daemon is not connected".to_string()),
                                    };
                                    let _ = thread_evt.send(UiEvent::SettingsSaved(result));
                                    ctx.request_repaint();
                                }
                                ClientCommand::QuitDaemon => {
                                    if let Some(c) = &client {
                                        let _ = c.quit().await;
                                    }
                                }
                            }
                        }
                    }
                }
            });
        })
        .expect("spawn rpc worker");
    (
        Worker {
            tx: cmd_tx,
            thread: Some(handle),
        },
        evt_rx,
    )
}

async fn connect_or_spawn() -> Result<RpcClient, String> {
    if let Ok(client) = RpcClient::connect().await {
        return Ok(client);
    }
    spawn_daemon();
    for _ in 0..50 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        if let Ok(client) = RpcClient::connect().await {
            return Ok(client);
        }
    }
    Err(format!(
        "could not reach the Outtakes daemon ({DAEMON_BUS_NAME})"
    ))
}

fn spawn_daemon() {
    let bin = outtakes_core::daemon_binary_path();
    let log_dir = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(".local/share/outtakes");
    let _ = std::fs::create_dir_all(&log_dir);
    let log_path = log_dir.join("outtakesd.log");
    let log_file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .ok();
    let mut cmd = std::process::Command::new(&bin);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    if let Some(file) = log_file {
        if let Ok(err) = file.try_clone() {
            cmd.stdout(std::process::Stdio::from(file));
            cmd.stderr(std::process::Stdio::from(err));
        }
    }
    let _ = cmd.spawn();
}
