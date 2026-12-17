# 0008: GStreamer appsink into an egui texture for video playback

## Context

The GTK UI used `GtkVideo`, which gave GStreamer playback, audio and seeking for free. egui has no video widget, and Outtakes already ships GStreamer plugins in Nix and the Flatpak runtime. The rewrite needs local MP4 playback, play/pause, accurate seeking, position polling and default-track audio.

## Decision

Use `gstreamer-rs` with a `playbin` pipeline and an `appsink` restricted to `video/x-raw,format=RGBA`. A dedicated frame path copies the latest decoded sample into a shared slot and the UI uploads it to an egui texture only when a new frame is available. Paused playback polls preroll samples so first frames and paused seeks update the preview. Audio uses playbin's default sink. The player is hidden behind a `VideoPlayer` trait in `outtakes-player`, with a GStreamer backend on Linux and an explicit unsupported stub elsewhere.

## Consequences

- Video decoding, audio sync and seeking stay on the existing GStreamer stack.
- Frame upload uses CPU RGBA copies for now; a future GPU/dmabuf path can replace the backend behind the same trait.
- Player tests run headlessly with a generated MP4 and fakesink audio.
- Other platforms can supply another backend without changing UI state.
