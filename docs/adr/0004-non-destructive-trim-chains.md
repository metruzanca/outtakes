# 0004: Non-destructive trim chains with hidden archived versions

## Context

Trimming game clips is common and quality matters. Vice trims in place with a lossless keyframe cut, which can miss exact boundaries and destroys the original. Outtakes wants exact cuts and no accidental loss, while keeping the library clean.

## Decision

Every trim re-encodes a new `_vN.mp4` version with exact in and out points (NVENC first, libx264 fallback), preserving all audio tracks. The clip sidecar keeps the ordered version list; the new trim becomes active and the previous version stays on disk hidden from the main library. A Versions control can restore any version. Deleting a clip removes the whole chain after confirmation.

## Consequences

- Trims are frame-accurate and reversible.
- Disk usage grows by one MP4 per trim; deleting a clip cleans all versions.
- File names stay stable at creation; editing title, game or tags never renames files.
