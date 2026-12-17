use outtakes_core::{ClipView, DAEMON_BUS_NAME, DAEMON_IFACE, DAEMON_PATH};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::{SettingsUpdate, SettingsView, Status};

#[derive(Debug, thiserror::Error)]
pub enum RpcError {
    #[error("dbus: {0}")]
    Dbus(#[from] zbus::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Message(String),
}

pub type Result<T> = std::result::Result<T, RpcError>;

async fn call<T: DeserializeOwned>(
    conn: &zbus::Connection,
    method: &str,
    body: &(impl Serialize + zbus::zvariant::Type),
) -> Result<T> {
    let reply = conn
        .call_method(
            Some(DAEMON_BUS_NAME),
            DAEMON_PATH,
            Some(DAEMON_IFACE),
            method,
            body,
        )
        .await?;
    let raw: String = reply.body().deserialize()?;
    Ok(serde_json::from_str(&raw)?)
}

async fn call_empty(
    conn: &zbus::Connection,
    method: &str,
    body: &(impl Serialize + zbus::zvariant::Type),
) -> Result<()> {
    conn.call_method(
        Some(DAEMON_BUS_NAME),
        DAEMON_PATH,
        Some(DAEMON_IFACE),
        method,
        body,
    )
    .await?;
    Ok(())
}

#[derive(Clone, Debug)]
pub struct RpcClient {
    conn: zbus::Connection,
}

impl RpcClient {
    pub async fn connect() -> Result<Self> {
        let conn = zbus::Connection::session().await?;
        let reply = conn
            .call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "NameHasOwner",
                &(DAEMON_BUS_NAME,),
            )
            .await?;
        let has: bool = reply.body().deserialize()?;
        if !has {
            return Err(RpcError::Message(
                "Outtakes daemon is not running".to_string(),
            ));
        }
        Ok(Self { conn })
    }

    pub async fn status(&self) -> Result<Status> {
        call(&self.conn, "Status", &()).await
    }

    pub async fn list_clips(&self) -> Result<Vec<ClipView>> {
        call(&self.conn, "ListClips", &()).await
    }

    pub async fn save_clip(&self) -> Result<()> {
        call_empty(&self.conn, "SaveClip", &()).await
    }

    pub async fn update_clip(
        &self,
        id: &str,
        title: &str,
        game: &str,
        tags_csv: &str,
    ) -> Result<ClipView> {
        call(&self.conn, "UpdateClip", &(id, title, game, tags_csv)).await
    }

    pub async fn trim_clip(&self, id: &str, start: f64, end: f64) -> Result<ClipView> {
        call(&self.conn, "TrimClip", &(id, start, end)).await
    }

    pub async fn restore_clip_version(&self, id: &str, file: &str) -> Result<ClipView> {
        call(&self.conn, "RestoreClipVersion", &(id, file)).await
    }

    pub async fn delete_clip(&self, id: &str) -> Result<()> {
        call_empty(&self.conn, "DeleteClip", &(id,)).await
    }

    pub async fn reveal_clip(&self, id: &str) -> Result<()> {
        call_empty(&self.conn, "RevealClip", &(id,)).await
    }

    pub async fn share_clip(&self, id: &str, preset: &str) -> Result<()> {
        call_empty(&self.conn, "ShareClip", &(id, preset)).await
    }

    pub async fn settings(&self) -> Result<SettingsView> {
        call(&self.conn, "GetSettings", &()).await
    }

    pub async fn set_settings(&self, update: &SettingsUpdate) -> Result<()> {
        let raw = serde_json::to_string(update)?;
        call_empty(&self.conn, "SetSettings", &(raw,)).await
    }

    pub async fn quit(&self) -> Result<()> {
        call_empty(&self.conn, "Quit", &()).await
    }
}
