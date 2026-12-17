# 0011: Presigning redirect proxy and virtual-hosted-style S3 support

> Superseded in part by ADR 0012: the proxy now streams through instead of redirecting so Discord embeds and direct browser playback receive video responses directly.

## Context

Railway Storage Buckets, like many S3-compatible services, are private. Outtakes builds permanent share links from a configured public base URL and uploads objects with static SigV4 credentials. Public bucket access is not available on Railway, while Railway's bucket egress is free and service egress is billed. Railway also uses virtual-hosted-style bucket URLs by default, contrary to Outtakes' original path-style-only uploader.

## Decision

Add a small standalone Rust service in `share-proxy/` designed for Railway. A request for `/<key>` validates the key and returns a temporary redirect to a freshly signed presigned GET URL for the private bucket. The service only signs read URLs with read-only credentials; object bytes never pass through the service, and bucket Range support handles seeking. Keys can be restricted with `ALLOWED_PREFIX`.

Add a `path_style` setting to Outtakes' S3 config, defaulting to true to preserve existing configurations. When off, the uploader places the bucket in the endpoint host and signs virtual-hosted-style requests. The proxy supports both styles too; it defaults to virtual-hosted-style for Railway.

## Consequences

- Outtakes' public base URL can point at the proxy while links remain permanent; each visit gets a fresh presigned URL.
- Railway service egress stays tiny and bucket egress stays free.
- Uploads to newer virtual-hosted-style buckets work by disabling Path-style URLs in Settings.
- Existing path-style configurations remain the default until changed.
