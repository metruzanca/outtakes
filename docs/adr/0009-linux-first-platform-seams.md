# 0009: Linux-first platform seams for future macOS and Windows support

## Context

The rewrite targets Linux first: GSR capture, evdev hotkeys, StatusNotifierItem tray, Flatpak host tools and XDG autostart are Linux services. The code should not close the door on macOS or Windows later.

## Decision

Keep portable logic in `outtakes-core` with no target-specific code. Put OS services behind traits or modules in `outtakes-platform`, and keep the video engine behind `outtakes-player::VideoPlayer`. Linux implementations use `flatpak-spawn`, evdev, fastframe-tray/fastframe-autostart and GStreamer. Other targets compile with explicit unsupported stubs for hotkeys, recorder, tray and playback until native backends are added. The UI and RPC DTOs use portable Rust types; Linux-specific IPC remains isolated in the daemon service/client layer.

## Consequences

- Linux ships complete functionality now.
- Porting to another OS means adding platform modules, a recorder/capture backend and a player backend rather than restructuring core logic.
- Linux system calls and paths do not leak into domain logic or UI state.
