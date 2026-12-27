# 0013: Flat upload keys and normalized public base URLs

## Context

Uploaded object keys repeated the clip ID as a directory and again as the filename prefix, producing long public links. Public base URLs entered without a scheme also produced links that failed when pasted into browsers or chat apps.

## Decision

Store uploaded objects directly under the configured prefix followed by the filename and preset, without a clip-ID directory. Normalize the configured public base URL by trimming whitespace and trailing slashes and adding `https://` when no scheme is present. The uploader applies the same normalization so existing config files produce working links immediately.

Share records whose stored URL does not match the current object key are re-uploaded when Upload is clicked again, reusing the existing cached share copy.

## Consequences

- New links are `<public base URL>/<filename>-<preset>.mp4`, plus the configured path prefix when set.
- Base URLs such as `outtakes.zanca.dev` become `https://outtakes.zanca.dev`.
- Existing uploaded objects and their old URLs remain valid; clicking Upload migrates a clip to the shorter key.
