#![allow(clippy::collapsible_if)]
use std::path::Path;

/// One decoded video frame in RGBA order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// A playback engine behind the UI's video surface.
pub trait VideoPlayer: Send {
    fn load(&mut self, path: &Path, preview_size: Option<(u32, u32)>) -> Result<(), String>;
    fn play(&mut self) -> Result<(), String>;
    fn pause(&mut self) -> Result<(), String>;
    fn seek(&mut self, seconds: f64) -> Result<(), String>;
    fn position(&self) -> Option<f64>;
    fn duration(&self) -> Option<f64>;
    fn is_playing(&self) -> bool;
    fn take_frame(&mut self) -> Option<Frame>;
    fn error(&self) -> Option<String>;
    fn eos(&self) -> bool;
    fn stop(&mut self);
}

/// Thin wrapper selecting the platform player backend.
pub struct Player {
    inner: Box<dyn VideoPlayer>,
}

impl std::fmt::Debug for Player {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Player").finish_non_exhaustive()
    }
}

impl Player {
    #[cfg(target_os = "linux")]
    pub fn new() -> Result<Self, String> {
        let fake_audio = std::env::var("CLIP_PLAYER_SILENT")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        Self::with_fake_audio(fake_audio)
    }

    #[cfg(target_os = "linux")]
    pub fn with_fake_audio(fake_audio: bool) -> Result<Self, String> {
        Ok(Self {
            inner: Box::new(gst::GstPlayer::new(fake_audio)?),
        })
    }

    #[cfg(not(target_os = "linux"))]
    pub fn new() -> Result<Self, String> {
        Ok(Self {
            inner: Box::new(UnsupportedPlayer),
        })
    }

    #[cfg(not(target_os = "linux"))]
    pub fn with_fake_audio(_fake_audio: bool) -> Result<Self, String> {
        Self::new()
    }

    pub fn load(&mut self, path: &Path, preview_size: Option<(u32, u32)>) -> Result<(), String> {
        self.inner.load(path, preview_size)
    }

    pub fn play(&mut self) -> Result<(), String> {
        self.inner.play()
    }

    pub fn pause(&mut self) -> Result<(), String> {
        self.inner.pause()
    }

    pub fn seek(&mut self, seconds: f64) -> Result<(), String> {
        self.inner.seek(seconds)
    }

    pub fn position(&self) -> Option<f64> {
        self.inner.position()
    }

    pub fn duration(&self) -> Option<f64> {
        self.inner.duration()
    }

    pub fn is_playing(&self) -> bool {
        self.inner.is_playing()
    }

    pub fn take_frame(&mut self) -> Option<Frame> {
        self.inner.take_frame()
    }

    pub fn error(&self) -> Option<String> {
        self.inner.error()
    }

    pub fn eos(&self) -> bool {
        self.inner.eos()
    }

    pub fn stop(&mut self) {
        self.inner.stop()
    }
}

#[cfg(not(target_os = "linux"))]
struct UnsupportedPlayer;

#[cfg(not(target_os = "linux"))]
impl VideoPlayer for UnsupportedPlayer {
    fn load(&mut self, _path: &Path, _preview_size: Option<(u32, u32)>) -> Result<(), String> {
        Err("video playback is not implemented on this platform yet".to_string())
    }
    fn play(&mut self) -> Result<(), String> {
        Err("video playback is not implemented on this platform yet".to_string())
    }
    fn pause(&mut self) -> Result<(), String> {
        Err("video playback is not implemented on this platform yet".to_string())
    }
    fn seek(&mut self, _seconds: f64) -> Result<(), String> {
        Err("video playback is not implemented on this platform yet".to_string())
    }
    fn position(&self) -> Option<f64> {
        None
    }
    fn duration(&self) -> Option<f64> {
        None
    }
    fn is_playing(&self) -> bool {
        false
    }
    fn take_frame(&mut self) -> Option<Frame> {
        None
    }
    fn error(&self) -> Option<String> {
        None
    }
    fn eos(&self) -> bool {
        false
    }
    fn stop(&mut self) {}
}

#[cfg(target_os = "linux")]
mod gst;
