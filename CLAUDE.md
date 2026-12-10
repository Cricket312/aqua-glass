# Aqua Glass — notes for Claude

Aqua Glass is a native Rust music client for Windows: egui/eframe with the glow backend,
Spotify plus local files. It is a workspace:

* `aqua-core`, `aqua-providers` and `aqua-radio` are the portable crates, with no
  UI/audio/OS dependencies.
* The app is the root crate (`src/`).

Read README.md for features and architecture. RELEASING.md covers releases, signing and
the installer.

## Rules that always apply

* **Never start an official release on your own.** Changing, committing or pushing code
  is not a release. Run `scripts/release.sh prepare …` only when the owner asks for a
  release of a specific version, and `scripts/release.sh push vX.Y.Z` only when they have
  explicitly authorised publishing it. Pushing a `v*` tag publishes an update to every
  installed copy.
* Ordinary work is pushed with `git push origin master:main`. No tags.
* Never commit secrets: no private keys (`*.key`, `aqua-update-*.key`), tokens, `.env`,
  user data (`data/`, `portable.txt`) or build output (`dist/`, `target/`, `release/`).
  `.gitignore` covers these, but check `git status` before committing.
* Never embed GitHub tokens or any credentials in the app. Never log tokens. Exported
  settings never contain secrets; they live in Windows Credential Manager (service
  `AquaGlass`).
* Every optional feature is toggleable in `src/features.rs`, with a RAM rating. The RAM
  target is 200 MB.
* No fake toggles, invented benchmarks or simulated functionality. Document limitations
  honestly (README › Known limitations).
* No browser automation, DRM bypass or credential extraction.
* Don't redesign or re-theme unrelated UI.
* Don't reintroduce removed integrations (YouTube Music was removed in 0.6).
* User data must survive upgrades: migrate settings, never reset them to defaults.
* Commit messages end with the attribution lines given in the session. Never put model
  names or ids into repository files.

## Versioning and changelog

* The single source of the version is `[workspace.package] version` in the root
  `Cargo.toml`. `scripts/version.sh` prints it.
* Put changes under `## Unreleased` at the top of `CHANGELOG.md` as you make them.
  `release.sh prepare` turns that into `## X.Y.Z — date`. The release notes are that
  section, extracted with `scripts/changelog-section.sh X.Y.Z`.
* Semver: patch = fixes; minor = features and other compatible changes; major =
  incompatible.

## Build and test

```bash
CARGO_INCREMENTAL=0 cargo test --workspace          # all tests
CARGO_INCREMENTAL=0 cargo test --lib update::       # updater: manifest, signatures, downloads (local HTTP server)
cargo build --release --target x86_64-pc-windows-gnu   # Windows exe (MinGW cross-compile)
scripts/build-installer.sh                          # dist/AquaGlass-Setup-<v>-x64.exe (needs makensis)
scripts/package-windows.sh                          # exe + installer + portable zip + SHA256SUMS
cargo run --example feature_table                   # regenerate the feature table in docs/CONFIGURATION.md
```

* **Disk space is limited in cloud sessions.** Build with `CARGO_INCREMENTAL=0` and, for
  debug/test builds, `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0`. Delete old
  `target/*/deps/aqua_glass-*` binaries if space runs out.
* If the system packages are missing: `apt-get install mingw-w64 nsis`. Linux builds also
  need `libasound2-dev libxkbcommon-dev libgl1-mesa-dev libx11-dev libudev-dev libdbus-1-dev`.
* After building with a temporarily changed version, check that the exe really is the one
  you expect before testing it: `strings exe | grep AquaGlass/`. A build with different
  Cargo features (for example together with an example) can leave an older exe in place.

### Running the Windows build under Wine

Wine 9 crashes at startup with the cloud session's environment. Run it with a clean one:

```bash
env -i PATH=/usr/bin:/bin HOME=/root DISPLAY=:99 WINEPREFIX=/tmp/wpfx WINEDEBUG=-all \
  /usr/lib/wine/wine64 'C:\path\aqua-glass.exe'
```

* Start `Xvfb :99` first.
* Use `wine64 cmd /c 'Setup.exe /S /D=C:\My Dir'` to pass an unquoted `/D=` path with
  spaces. Wine's argv quoting breaks it otherwise.
* Under Wine, Credential Manager, toasts and SMTC are not faithful, so say so when
  reporting results.

### Testing updates locally

1. Build version A and install it.
2. Build version B with a higher version and sign it with
   `update_tool release <ver> <installer> http://127.0.0.1:8765 notes.md <dir>`.
3. Serve `<dir>` with `python3 -m http.server 8765`.
4. Start A with `AQUA_GLASS_UPDATE_URL=http://127.0.0.1:8765`.

RELEASING.md › "Testing an update before releasing it" has the full commands.

## Where things are

| Area | Files |
|---|---|
| Updater | `src/update/` (`manifest.rs` signatures and versions, `download.rs` HTTPS and resume, `install.rs` install kind / installer launch / portable import / data removal, `keys.rs` trusted public keys, `mod.rs` the `Updater` state machine, `tests.rs`) |
| Updater UI | `src/ui/settings.rs` (`updates()`), the update button in `src/ui/shell.rs` `top_bar`, `install_update*` and `on_exit` in `src/ui/mod.rs` |
| Installer | `installer/aqua-glass.nsi`, `installer/aqua-glass.ico` (regenerate with `cargo run --example make_icon`) |
| Release tooling | `scripts/release.sh`, `scripts/version.sh`, `scripts/changelog-section.sh`, `examples/update_tool.rs`, `.github/workflows/release.yml`, `.github/workflows/ci.yml` |
| Data directory | `src/util.rs` (`data_dir`: portable `data\` / `AQUA_GLASS_HOME` / `%APPDATA%\AquaGlass\config`) |
| Feature registry | `src/features.rs` |
