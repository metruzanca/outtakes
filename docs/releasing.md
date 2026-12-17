# Releasing

Flatpak releases are driven by tags. Pushing a `v*` tag is the only way to publish, so every version in the published repository is also a GitHub Release.

## Steps

1. Bump the version in `crates/outtakes-core/src/ids.rs`:

   ```rust
   pub const VERSION: &str = "0.1.0";
   ```

2. Commit it:

   ```sh
   git commit -am "chore(release): v0.1.0"
   ```

3. Tag and push:

   ```sh
   git tag -a v0.1.0 -m v0.1.0
   git push origin v0.1.0
   ```

The `Flatpak` workflow runs the CI checks first. Only when they pass does it check that the tag matches `VERSION`, build the bundle, sign and publish it to the gh-pages repository, and attach the `.flatpak` bundle to a GitHub Release. Users get updates through `flatpak update`.

## Notes

- The release is gated on the checks, so a red commit fails before anything is built or published.
- The workflow builds from the tagged commit. The manifest uses the checkout as its source, so no URL or checksum changes between releases.
- Signing uses the `FLATPAK_GPG_PRIVATE_KEY` and `FLATPAK_GPG_KEY_ID` repository secrets. Update `GPGKey` in `io.github.metruzanca.Outtakes.flatpakrepo` if you use a new signing key.
- The Flatpak calls host `gpu-screen-recorder`, `gsr-cli`, `ffmpeg` and `pw-play` via `flatpak-spawn --host`. The host needs those tools installed.
