# 0003: Inverse-exclusion Game track and derived Mix track

## Context

The player wants separate Mic, Game and Discord tracks while excluding browser and Spotify audio. GSR runs continuously before a game or other app may start, and GSR app audio links match application names dynamically. Explicit per-game app name mappings would require maintenance and would miss unknown stream names. Normal media players only play audio track 1.

## Decision

Capture source tracks with repeated GSR `-a` flags: Mic from `default_input` or a pinned device, Game as `app-inverse` over an editable exclusion list (Discord is excluded because it has its own track; Spotify and common browsers are excluded by default), Discord as `app:<name>`, and optional extra app tracks. On clip finalization, run `ffmpeg` once to copy video, add a derived Mix track as track 1 by mixing every source track, and copy each source track after it with its name preserved. Share copies use only the Mix track.

## Consequences

- Any game launched after the daemon starts dynamically joins the Game track through PipeWire.
- An app not in the exclusion list lands in the Game track until the user excludes it.
- Multi-track files stay compatible with ordinary players because track 1 is the complete mix.
