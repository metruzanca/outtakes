# 0012: Stream proxy responses for Discord embeds and direct playback

## Context

The signing proxy originally returned a 302 to a presigned bucket URL. Discord did not reliably embed those redirects as playable video, and a shared link with an object key outside an optional prefix was rejected with only a raw 400. Direct video links need a `video/mp4` response with Content-Length and Range support.

## Decision

The proxy now streams the signed upstream GET/HEAD response through itself. It forwards Range requests, preserves 206 status and Content-Range, Content-Type, Content-Length, ETag and Last-Modified, and adds Accept-Ranges and inline Content-Disposition. Direct links play in browsers and Discord can read and embed the video. The optional ALLOWED_PREFIX remains available for deployments that want it, but is left unset by default in the Railway service.

## Consequences

- Shared links return actual video bytes without redirects; Discord embeds and browser playback work.
- Service egress now carries video traffic and is billed by Railway, unlike a redirect.
- HEAD and Range probes are supported for media players and link unfurlers.
