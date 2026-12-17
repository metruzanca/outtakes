# 0005: Flatpak orchestrates host capture tools

> Superseded in part by ADR 0007 and ADR 0008 (Rust/egui/Flatpak host tools remain; GTK/Go specifics are obsolete).

## Context

Outtakes depends on `gpu-screen-recorder`, `gsr-cli`, `ffmpeg`, `ffprobe` and `pw-play` plus PipeWire application audio and evdev access. Bundling and configuring GPU capture inside the Flatpak sandbox would duplicate the host setup and complicate driver and portal access. The user runs NixOS with these tools on the host and wants both Nix and Flatpak packaging with a full release pipeline.

## Decision

The Flatpak bundles only `outtakes` and `outtakesd` built with Go and GTK from the GNOME 51 runtime. Host tools are invoked with `flatpak-spawn --host` (with `--watch-bus` for the long-lived recorder), host `/proc` is scanned with a shell command for game tags, and permissions include `org.freedesktop.Flatpak`, `--device=all`, home filesystem, PulseAudio and Wayland sockets, and the StatusNotifierItem watcher. Nix packaging wraps the binaries with `PUREGOTK_LIB_FOLDER` and GStreamer plugin paths. Release publication follows Overheard's tag-driven Flatpak workflow.

## Consequences

- The Flatpak is small and shares the host recording stack.
- Host tools are a prerequisite for the Flatpak.
- Game process scanning and autostart inside the sandbox go through host portal/spawn paths.
