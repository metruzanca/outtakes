# Outtakes

> **Outtakes is archived.** Development continues in [Killcam](https://github.com/metruzanca/killcam), a Blood rewrite with compatible clips, settings, and existing shared links. See the [Killcam README](https://github.com/metruzanca/killcam#readme) for install and migration instructions.

<img width="1180" height="760" alt="image" src="https://github.com/user-attachments/assets/ec440faf-0ae3-4e63-9ae2-38f024308cb4" />


Instant-replay game clipping for Linux with multi-track audio, non-destructive trim, and S3-compatible sharing.

Press **F9** while playing to save the last 30 seconds. Outtakes runs a native Rust egui window plus a tray daemon, keeps `gpu-screen-recorder` recording the full display in a 2 minute replay buffer, and stops recording when you quit from the tray.

## Features

- **Always-on replay buffer.** `gpu-screen-recorder` records the full display continuously while Outtakes runs. F9 or the tray menu saves the last 30 seconds (configurable).
- **Game tags from the game list.** At save time Outtakes scans running processes against a bundled game list plus your custom entries. One running game auto-tags the clip; otherwise leave it untagged and edit it later. Free-form tags and titles are editable per clip.
- **Multi-track audio with a mix track.** Clips keep separate Mic, Game, Discord and extra app tracks, plus a derived mixed track as track 1 so normal players and share copies carry all audio. The Game track captures all application audio except an editable exclusion list (Discord has its own track; Spotify and common browsers are excluded by default). Browser and Spotify audio is never recorded into Game unless you remove them from the exclusions.
- **Non-destructive exact trim.** Drag the two handles on the visual timeline or click the bar to preview; start and end timestamp fields stay in sync with the handles for fine-tuning. Trims re-encode a new version with exact in and out points and preserve every audio track. The original and older trims stay in the version list.
- **Share presets.** Produce Good (1080p H.264/AAC around 8 Mbps), Small (720p around 4 Mbps), or an Original remux. Share copies are cached under `shares/` and reused when the active version and preset did not change.
- **S3-compatible upload.** Upload a share copy to MinIO, Cloudflare R2, Backblaze B2 or AWS S3 with static credentials. Links are permanent public URLs built from your configured public base URL.
- **Native desktop UX.** A Rust egui/fastframe window with clip library, video player, trim controls, share status and settings, plus a StatusNotifierItem tray icon with Open Outtakes, Save clip now, and Quit.

## Install

### NixOS

```sh
nix run github:metruzanca/outtakes
```

Or add the package from this flake:

```nix
inputs.outtakes.url = "github:metruzanca/outtakes";
# packages = [ outtakes.packages.${system}.default ];
```

Outtakes needs `gpu-screen-recorder` and `gsr-cli` from gpu-screen-recorder 6.1.x, plus `ffmpeg`, `ffprobe` and `pw-play` on the host.

### Flatpak

```sh
flatpak remote-add --if-not-exists --user outtakes https://metruzanca.github.io/outtakes/io.github.metruzanca.Outtakes.flatpakrepo
flatpak install --user outtakes io.github.metruzanca.Outtakes
```

The Flatpak bundles only Outtakes and its daemon. It calls host `gpu-screen-recorder`, `gsr-cli`, `ffmpeg`, `ffprobe` and `pw-play` through `flatpak-spawn --host`. The host needs those tools installed (on NixOS, enable gpu-screen-recorder, ffmpeg and pipewire in your configuration).

Build and install locally with `mise run build-flatpak` (requires `flatpak-builder`).

### From source

```sh
nix-shell
cargo build --workspace --release
```

Run the daemon and window:

```sh
./target/release/outtakesd &
./target/release/outtakes
```

## Usage

- **F9** saves a clip. The hotkey is read directly from `/dev/input/event*`, so your user must be in the `input` group. Configure another key in Settings.
- **Tray icon.** The white tray icon shows recording is healthy; its tooltip and menu show whether the recorder is starting, saving, or in error. Menu items: Open Outtakes, Save clip now, Quit. Quit stops `gpu-screen-recorder` before the daemon exits.
- **Window close.** Closing the window exits only the UI. The tray daemon and recording keep running. Quit from the tray stops both. If no tray is available, closing the window also quits the daemon so nothing is left recording without a visible indicator.
- **Main window.** Library list with search on the left; selected clip video player, details, trim, versions, share and delete actions on the right. Settings has recording, audio tracks, game list, S3, sound, hotkey, and autostart options.

### Audio roles

- **Mic**: default input or a pinned audio device.
- **Game**: all application audio except the exclusion list. Edit exclusions as comma separated PipeWire app names. Active app streams are shown in Settings.
- **Discord**: `app:<discord app name>`, default `discord`.
- **Extra app tracks**: `Name=app; Name2=app2` adds explicit app tracks.
- **Mix**: track 1 of every saved clip is generated by `ffmpeg` from all selected source tracks. The individual tracks follow it in the MP4.

Applications are matched by name through GSR's PipeWire audio capture. GSR links streams dynamically, so games or apps launched after the daemon starts still join their tracks. New unlisted apps land in the Game track until you add them to the exclusion list.

### Outtakes files and metadata

Outtakes live in `~/Videos/Outtakes` by default (editable in Settings). Each clip entry has one JSON sidecar named after its original clip:

```
~/Videos/Outtakes/
  Outtakes_2026-12-14_19-30-00_Overwatch-2.mp4
  Outtakes_2026-12-14_19-30-00_Overwatch-2.json
  outtakes_shared_v2.mp4
  shares/<clip-id>/good.mp4
```

- The sidecar stores `id`, `title`, `game`, `tags`, `tracks`, versions, duration, dimensions and share records. Changing title, game or tags does not rename the MP4.
- Trims create `_vN.mp4` files and keep earlier versions hidden from the library; use the Versions control to restore an older one.
- Deleting a clip removes all its versions, its sidecar, its share copies, and cached thumbnails after confirmation.
- Share copies are cached under `shares/<clip-id>/<preset>.mp4`, excluded from library scanning. If the active version and preset are unchanged, Upload reuses the cached file without re-encoding.

### Share settings

Configure in Settings:

- Endpoint URL (for example `https://s3.example.com` or an R2 endpoint)
- Path-style URLs (on by default; turn off for buckets that use virtual-hosted-style URLs, such as newer Railway Storage Buckets)
- Region (default `us-east-1`)
- Bucket and path prefix
- Public base URL, for example `https://media.example.com` (missing schemes are saved with `https://`)
- Access key and secret key (stored in `~/.config/outtakes/secrets.json`, mode `0600`)

Uploads use S3 requests signed with AWS Signature Version 4, in path-style or virtual-hosted-style form. The object key is `<prefix>/<filename>-<preset>.mp4`, without a clip-id directory. The resulting link is `<public base URL>/<object key>`, so the bucket or object must be publicly readable at that base URL. For a private bucket, point the public base URL at a signing redirect service such as `share-proxy/` (see its README). The proxy streams the video response so direct links play in browsers and Discord can embed them.

## Paths

- Config: `~/.config/outtakes/config.json`
- Secrets: `~/.config/outtakes/secrets.json` (0600)
- Cache and thumbnails: `~/.cache/outtakes`
- Clips: `~/Videos/Outtakes` (configurable)
- Daemon log when launched from the UI: `~/.local/share/outtakes/outtakesd.log`

Inside the Flatpak these follow the sandbox home under `~/.var/app/io.github.metruzanca.Outtakes`, except clips in `~/Videos/Outtakes` which map to your home folder.

## Architecture

- `outtakesd` owns the StatusNotifierItem tray, the `gpu-screen-recorder` child, the evdev hotkey listener, clip finalization, library operations, ffmpeg jobs, S3 uploads, autostart, and the D-Bus API.
- `outtakes` is an egui/fastframe application that talks to `outtakesd` over the session bus, renders video frames from GStreamer `playbin`/`appsink` into an egui texture, and shows the library and settings. It launches `outtakesd` automatically if absent.
- Capture uses GSR's IPC socket (`-ipc`) and `gsr-cli save-replay <seconds>`, which waits for the flush and prints the saved path. Because GSR saves a little more than the requested window for keyframe alignment, `outtakesd` finalizes the raw file with `ffmpeg` in one pass: it cuts the last configured seconds exactly (NVENC first, libx264 fallback when trimming is needed), adds the derived Mix AAC track as track 1, and preserves the source tracks with their names in an H.264/AAC MP4 with faststart. Short buffers that need no cut keep their video stream copied without re-encoding.
- Trim uses `ffmpeg` to re-encode exact ranges, trying `h264_nvenc` and falling back to `libx264`, preserving all audio tracks.
- Share encoding and upload run asynchronously in `outtakesd`; the UI polls clip state every second.

See `GLOSSARY.md` for vocabulary and `docs/adr/` for design decisions.

## Development

All development commands live in `mise.toml`:

```sh
mise dev             # build local binaries and run the app in dev mode
nix-shell --run 'mise dev'  # same, when not already inside the dev shell
mise dev-stop        # stop the local dev tray daemon
mise build           # build the UI and daemon binaries
mise fmt             # format Rust source files
mise test            # run Rust workspace tests in the Nix dev shell
mise check           # rustfmt, clippy, AppStream validation, ADR numbering, cargo test, cargo build
mise smoke-rpc       # daemon D-Bus smoke test on a private bus with fake GSR
mise build-flatpak   # build and install the local Flatpak
```

Tests are hermetic and need no display or capture device.

## Credits

- The bundled game list in `crates/outtakes-core/assets/games.json` is seeded from [Vice](https://github.com/splitshotz/Vice) (GPL-3.0-or-later). Names and process match strings are data; add your own games in Settings.
- Capture runs on [gpu-screen-recorder](https://git.dec05eba.com/gpu-screen-recorder) by dec05eba.
- UI uses [egui](https://github.com/emilk/egui) and [fastframe](https://fastframe.dev) crates, with GStreamer for video playback.
- The app and tray icons are adapted from Lucide `circle-fading-play` under the ISC license (see `data/icons/LICENSE-LUCIDE`).
