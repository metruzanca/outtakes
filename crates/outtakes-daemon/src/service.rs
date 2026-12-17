use std::sync::Arc;

use outtakes_rpc::{SettingsUpdate, SettingsView, Status};

use crate::daemon::Daemon;

pub struct DaemonService {
    pub daemon: Arc<Daemon>,
}

fn failed(err: impl std::fmt::Display) -> zbus::fdo::Error {
    zbus::fdo::Error::Failed(err.to_string())
}

#[allow(non_snake_case)]
#[zbus::interface(name = "io.github.metruzanca.Outtakes.Daemon")]
impl DaemonService {
    async fn Status(&self) -> zbus::fdo::Result<String> {
        let st: Status = self.daemon.status().await;
        serde_json::to_string(&st).map_err(failed)
    }

    async fn ListClips(&self) -> zbus::fdo::Result<String> {
        let views = self.daemon.list_clips().await.map_err(failed)?;
        serde_json::to_string(&views).map_err(failed)
    }

    async fn SaveClip(&self) -> zbus::fdo::Result<()> {
        self.daemon.trigger_clip();
        Ok(())
    }

    async fn UpdateClip(
        &self,
        id: &str,
        title: &str,
        game: &str,
        tags_csv: &str,
    ) -> zbus::fdo::Result<String> {
        let view = self
            .daemon
            .update_clip(id, title, game, tags_csv)
            .await
            .map_err(failed)?;
        serde_json::to_string(&view).map_err(failed)
    }

    async fn TrimClip(&self, id: &str, start: f64, end: f64) -> zbus::fdo::Result<String> {
        let view = self
            .daemon
            .trim_clip(id, start, end)
            .await
            .map_err(failed)?;
        serde_json::to_string(&view).map_err(failed)
    }

    async fn RestoreClipVersion(&self, id: &str, file: &str) -> zbus::fdo::Result<String> {
        let view = self
            .daemon
            .restore_clip_version(id, file)
            .await
            .map_err(failed)?;
        serde_json::to_string(&view).map_err(failed)
    }

    async fn DeleteClip(&self, id: &str) -> zbus::fdo::Result<()> {
        self.daemon.delete_clip(id).await.map_err(failed)
    }

    async fn RevealClip(&self, id: &str) -> zbus::fdo::Result<()> {
        self.daemon.reveal_clip(id).await.map_err(failed)
    }

    async fn ShareClip(&self, id: &str, preset: &str) -> zbus::fdo::Result<()> {
        self.daemon.share_clip(id, preset).await.map_err(failed)
    }

    async fn GetSettings(&self) -> zbus::fdo::Result<String> {
        let view: SettingsView = self.daemon.settings().await;
        serde_json::to_string(&view).map_err(failed)
    }

    async fn SetSettings(&self, raw: &str) -> zbus::fdo::Result<()> {
        let update: SettingsUpdate =
            serde_json::from_str(raw).map_err(|e| failed(format!("invalid settings JSON: {e}")))?;
        self.daemon.apply_settings(update).await.map_err(failed)
    }

    async fn Quit(&self) -> zbus::fdo::Result<()> {
        self.daemon.request_quit();
        Ok(())
    }
}
