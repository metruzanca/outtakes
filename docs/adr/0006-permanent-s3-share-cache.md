# 0006: Permanent S3 share links with cached share copies

## Context

The user wanted either YouTube or a personal media server, chose a personal server first, and left the server software undecided. YouTube adds OAuth client setup and a low default API upload quota. Keeping share re-encodes locally lets repeat shares avoid re-encoding, and permanent links work without expiry logic.

## Decision

Implement an S3-compatible uploader first using path-style requests signed with static SigV4 credentials. Store share copies at `shares/<clip-id>/<preset>.mp4` under the clips folder, excluded from library scanning, and record source file size/mtime in the sidecar so unchanged sources reuse the cached copy. Upload the share copy and build a permanent public URL from the configured public base URL plus object key. No presigned expiry. YouTube can be added later behind the same share action.

## Consequences

- Sharing works with MinIO, Cloudflare R2, Backblaze B2 and AWS S3 through one protocol.
- The bucket or reverse proxy must serve objects at the public base URL.
- Local share copies are retained until the clip is deleted.
