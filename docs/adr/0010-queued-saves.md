# 0010: Queue replay saves and finalize clips concurrently

## Context

GSR accepts only one `save-replay` request at a time, but finalizing a saved replay (mixing audio, exact trim, thumbnail, metadata) takes much longer than writing the raw file. Ignoring another F9 press or disabling Save while finalization runs makes Outtakes miss quick consecutive moments. GSR names its raw output by the second, so two saves started in the same second would also target the same path.

## Decision

Every save trigger queues its own job. Only the `gsr-cli save-replay` call is serialized behind a save lock; immediately after GSR returns a raw file, the daemon renames it to a unique hidden staging filename before releasing the lock. The saved chime plays as soon as GSR returns the raw file; waiting for file finalization, ffmpeg finalization, thumbnailing and sidecar writes then run independently and concurrently per clip. Outtakes stems are reserved in memory to prevent collisions. The daemon tracks the number of active saves for the `saving` status, while the UI Save button and tray Save action stay enabled.

## Consequences

- Pressing F9 or Save again while a previous clip is still saving queues another clip instead of dropping the request.
- Multiple finalization ffmpeg jobs may run in parallel, using more CPU while catching up; each clip's metadata stays independent.
- The staging directory can temporarily hold hidden `.clip-pending-*.mp4` raw files during finalization.
