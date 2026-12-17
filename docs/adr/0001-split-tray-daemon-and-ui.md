# 0001: Split the tray daemon and GTK UI into two processes

> Superseded in part by ADR 0007 (Rust workspace and egui UI). The two-process split remains.

## Context

Outtakes must keep recording and the tray indicator available while the window is closed, just like Overheard. Embedding GTK and GStreamer in the recorder process would keep their memory alive while only the tray is needed, and closing the window could not release GTK resources.

## Decision

Build two binaries: `outtakesd` owns the StatusNotifierItem tray, the recorder child, hotkeys, library operations and uploads without importing GTK; `outtakes` is a GTK4/puregotk client that talks to `outtakesd` over D-Bus. Launching the desktop entry starts `outtakesd` if absent and opens `outtakes`. Closing `outtakes` exits only the UI. Quit from the tray stops GSR and exits `outtakesd`. If no tray is available, closing the window also quits the daemon so no invisible recording is left behind.

## Consequences

- Closing the window releases GTK/GStreamer memory while recording continues.
- RPC and state live in JSON-over-D-Bus strings, matching the simple pattern used by Overheard.
- Two binaries need packaging in both Nix and Flatpak.
