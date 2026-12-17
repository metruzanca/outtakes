# 0007: Rust workspace with egui/fastframe UI and retained daemon split

## Context

The Go and GTK4 implementation coupled the desktop to libadwaita/puregotk and split the project across two languages once the UI is rewritten. The rewrite should use one language across UI and daemon while keeping the tray and recorder alive when the window closes.

## Decision

Build Outtakes as one Cargo workspace with two binaries: `outtakesd` owns the recorder supervisor, tray, hotkeys, library jobs, uploads and D-Bus service; `outtakes` is an egui/fastframe desktop UI that talks to it over the same JSON-over-D-Bus API. Shared domain logic, config formats, library sidecars, media commands and S3 signing live in `outtakes-core`. Linux-specific services live in `outtakes-platform` behind traits so future macOS and Windows implementations can replace them without changing core logic. Closing `outtakes` exits only the UI; closing with no tray calls `Quit` on the daemon.

## Consequences

- One Rust toolchain builds both binaries and shared types replace duplicated Go/UI representations.
- Existing config, secrets, sidecars, share copies and D-Bus method payloads remain compatible.
- Closing the window still releases UI and GStreamer memory while recording continues.
- Platform-specific backends are isolated and unsupported platforms fail explicitly rather than shaping core APIs.
