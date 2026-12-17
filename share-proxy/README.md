# outtakes-share-proxy

Small Railway service that sits in front of a private S3-compatible bucket and
streams shared Outtakes objects through a fresh presigned bucket request.

Requests to `GET /{key}` (and `HEAD`) validate the key, sign a bucket request,
and stream the response back with its `Content-Type`, `Content-Length`, Range
support, `Accept-Ranges` and inline `Content-Disposition`. Direct links play in
a browser and embed as playable videos in Discord. `GET /healthz` returns `ok`.

Streaming through the service means bytes count as Railway service egress,
whereas a redirect would leave egress with the bucket. The direct response is
kept because Discord embeds and direct browser playback need proper
`video/mp4`, length and Range responses.

## Environment

- `BUCKET`: S3 bucket name. On Railway this is the bucket service variable `BUCKET`.
- `ENDPOINT`: S3 endpoint, for example `https://t3.storageapi.dev`.
- `REGION`: S3 region, for example `auto`.
- `ACCESS_KEY_ID` / `SECRET_ACCESS_KEY`: bucket credentials. If present, the
  `READ_ONLY_ACCESS_KEY_ID` / `READ_ONLY_SECRET_ACCESS_KEY` names are preferred.
- `S3_PATH_STYLE`: `false` by default for virtual-hosted-style URLs. Set to
  `true` for older path-style buckets.
- `ALLOWED_PREFIX`: optional key prefix restriction, for example `clips`.
- `PRESIGN_EXPIRY_SECS`: signed URL lifetime, default `3600`, clamped to
  `60..=604800`.
- `PORT`: listen port, default `8080`. The service binds `0.0.0.0`.

## Deploying on Railway

1. Create a service from this directory (`share-proxy/`).
2. Attach the bucket's read-only credentials to the service using variable
   references:
   - `ACCESS_KEY_ID=${{Bucket.READ_ONLY_ACCESS_KEY_ID}}`
   - `SECRET_ACCESS_KEY=${{Bucket.READ_ONLY_SECRET_ACCESS_KEY}}`
   - `BUCKET`, `ENDPOINT`, `REGION` from the bucket.
3. Expose a Railway domain for the service.
4. In Outtakes Settings, set the S3 **Public base URL** to that domain and disable
   **Path-style URLs** for newer Railway buckets.
5. Leave `ALLOWED_PREFIX` unset unless Outtakes is configured with a known path
   prefix; otherwise links without that prefix return `400`.
