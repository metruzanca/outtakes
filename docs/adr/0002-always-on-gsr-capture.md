# 0002: Always-on full-display capture through GSR only

## Context

The original wish list included stopping the recorder when no game is running. Focused-window detection on GNOME Wayland is unreliable, and the selected UX for version one is simpler: record continuously like Vice, use the game list only for tags, and disarm by quitting the app. Supporting multiple capture backends adds code paths this personal Linux tool does not need.

## Decision

`gpu-screen-recorder` is the only capture backend. It records the full display at 60 fps with a 120 second replay buffer, NVENC chosen automatically by GSR, MP4/AAC output. It starts when `outtakesd` starts and stops when `outtakesd` quits; there is no game-triggered arming. F9 and the tray call `gsr-cli -ipc ... save-replay <seconds>` to save the last 30 seconds. The game list only supplies tags, scanned from processes at save time.

## Consequences

- Capture state has one backend and one lifecycle, with no auto-selection or fallback matrix.
- Recording uses a small amount of memory even outside games.
- A game must run on the machine whose `/proc` the daemon can scan, either directly or through `flatpak-spawn --host`.
