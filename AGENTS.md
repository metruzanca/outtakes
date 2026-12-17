# AGENTS.md

- All dev commands live in mise. Use `mise dev` to build the local binaries and run the app in dev mode with a local tray daemon, `mise dev-stop` to stop it, `mise build`, `mise fmt`, `mise test`, `mise check` (format, clippy, tests, build, AppStream validation, ADR numbering), `mise smoke-rpc`, and `mise build-flatpak`. Do not invoke cargo, nix-shell, or other dev commands directly when a mise task exists.
- Tests are hermetic and need no display or capture device.
- D-Bus smoke test: `mise run smoke-rpc` starts the daemon on a private bus with a fake recorder and exercises the RPC surface.
- Vocabulary: `GLOSSARY.md` defines clip entry, active version, original, mix track, source track, game track, exclusion list, game list, share preset, share copy, share record.
- Layout: Cargo workspace with `crates/outtakes-core` (shared domain logic), `crates/outtakes-platform` (OS services), `crates/outtakes-player` (video backend), `crates/outtakes-rpc` (D-Bus DTOs/client), `crates/outtakes-daemon` (`outtakesd`) and `crates/outtakes-ui` (`outtakes`).
- Keep daemon code free of egui/winit/GStreamer. The UI calls the daemon only through the D-Bus API in `crates/outtakes-rpc`.
- Design decisions for non-obvious choices get an ADR in `docs/adr/`. Filenames are `NNNN-slug.md`; numbering must be unique.
- Release process: `docs/releasing.md`. Pushing a `v*` tag triggers CI, Flatpak bundle build and repository publishing.
