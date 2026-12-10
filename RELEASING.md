# Releasing Aqua Glass

This file covers how an official version reaches users: the installer, signed update
packages, GitHub Releases and the in-app updater. It also covers the one-time repository
setup and how to look after the signing keys.

**An official release happens only when the owner explicitly asks for one.** Code changes,
commits and branch pushes never publish anything. Only pushing a tag like `v1.2.0` starts
`.github/workflows/release.yml`.

---

## 1. How it fits together

```
 scripts/release.sh prepare 1.2.0      local: bump version, date the changelog, test, commit, tag
 scripts/release.sh push v1.2.0        push branch + tag  (only with the owner's go-ahead)
            │
            ▼
 .github/workflows/release.yml  (runs for tags vX.Y.Z only)
   check the tag = Cargo.toml version, and that CHANGELOG.md has a section for it
   cargo test --workspace
   cross-compile the Windows exe (release profile)
   build AquaGlass-Setup-1.2.0-x64.exe (NSIS) + the portable zip
   sign: AquaGlass-Setup-1.2.0-x64.exe.sig, latest.json, latest.json.sig
   verify the signatures with the public keys compiled into the app
   create the GitHub Release as a draft → attach everything → publish as "latest"
            │
            ▼
 Installed copies (Settings › General › Updates)
   GET https://github.com/Cricket312/aqua-glass/releases/latest/download/latest.json(.sig)
   verify signature → newer? → notify → (user clicks) download, verify SHA-256 + signature
   → (user clicks) installer runs silently, Aqua Glass restarts
```

If any step fails, the workflow stops before the release is published. Installed copies
never see a release that has a missing or unverified file.

### What installed copies accept

* **Only stable releases.** `releases/latest` on GitHub never points at drafts or
  prereleases. The app also rejects any version with a prerelease suffix (`1.3.0-beta.1`).
* **Only newer versions.** Equal or older versions are ignored, so a downgrade is never
  offered. The installer also refuses a silent downgrade (exit code 3).
* **Only signed files.**
  * The manifest (`latest.json`) has to carry a valid Ed25519 signature from a key in
    `src/update/keys.rs`.
  * The installer has to match the size, SHA-256 and signature in the manifest.
  * Downloads use HTTPS, and redirects to plain HTTP are refused.
  * Anything else is rejected and deleted.
* **Never without the user.** The app only checks by itself; downloading and installing
  always need a click.
  * If music is playing, the app asks before restarting. "Install when I quit" waits
    until the user closes Aqua Glass.
* **GitHub down or offline?** The check fails quietly and is retried after an hour, and
  Aqua Glass keeps working normally.
* **Interrupted downloads** resume where they stopped (HTTP Range), or start over if the
  server doesn't support resuming.

### Version numbers

* The only place the version lives is `version` under `[workspace.package]` in the
  root `Cargo.toml`. Every crate inherits it, and the app reads it at compile time.
* `scripts/version.sh` prints it.
* Versions follow [Semantic Versioning](https://semver.org):
  * **patch** (1.2.**3**) for fixes;
  * **minor** (1.**3**.0) for new features and other backwards-compatible changes;
  * **major** (**2**.0.0) when settings or data can't be carried forward automatically,
    or behaviour changes incompatibly.

---

## 2. One-time repository setup

Do these steps once, in this order, before the first release.

1. **Repository visibility.** The updater downloads release files without signing in, so
   the releases have to be public. `Cricket312/aqua-glass` is public already. If you
   make it private, see [§5](#5-private-repositories).

2. **Actions permissions.** Go to *Settings → Actions → General*:
   * Under *Workflow permissions*, choose **Read and write permissions**. The release
     workflow needs it to create releases; `release.yml` also asks for `contents: write`
     itself.
   * Allow GitHub Actions to run (the default).

3. **Tag protection (recommended).** Go to *Settings → Rules → Rulesets → New tag
   ruleset*:
   * Target `v*`.
   * Enable *Restrict creations*, *Restrict updates* and *Restrict deletions*.
   * Add yourself to the bypass list.

   Only you can then create release tags.

4. **The signing secret.** Go to *Settings → Secrets and variables → Actions → New
   repository secret*:
   * Name: `AQUA_UPDATE_SIGNING_KEY`
   * Value: the single line inside your **release** private key file
     (`aqua-update-<id>.key`, see §3).
   * Never store the recovery key on GitHub.

5. **Check it.** Open the *Actions* tab after your next push. The *CI* workflow
   (`ci.yml`) runs the tests on every push and pull request but never releases anything.

---

## 3. Signing keys

Two kinds of signature are involved, and they are different things:

| | Update signature (this project) | Windows Authenticode |
|---|---|---|
| What it proves | the file was published by the holder of the Aqua Glass release key | the exe was signed by a company/person verified by a certificate authority |
| Who checks it | Aqua Glass's updater, before running an installer | Windows (SmartScreen, UAC, "Unknown publisher") |
| Cost | free (Ed25519 key you generate) | a paid code-signing certificate (or a paid signing service) |
| Used here | **yes**, mandatory for every update | **no** |

Because the exe and installer have no Authenticode signature, Windows SmartScreen may
say *"Windows protected your PC"* the **first** time someone runs the installer by hand.
They can click **More info → Run anyway**.

In-app updates don't need that step: the updater has already verified its own signature
before it starts the installer.

If you later buy a code-signing certificate:
* sign `aqua-glass.exe` and the setup exe in `release.yml` before the "Sign the installer
  and the update manifest" step, for example with `osslsigncode` using a certificate
  stored as another secret;
* nothing else changes.

### Keys in use

`src/update/keys.rs` lists the trusted **public** keys:

* `release` — the private key is the `AQUA_UPDATE_SIGNING_KEY` secret. It signs every
  release.
* `recovery` — the private key is kept **offline** by you and never put on GitHub. It is
  used only if the release key is lost or leaked.

The private keys are never in this repository. `.gitignore` excludes `*.key`, `*.pem`,
`*.pfx`, `*.p12` and `aqua-update-*.key`.

### Generating keys (do this to replace the current ones)

```bash
cargo run --release --example update_tool -- keygen ~/aqua-keys/release
cargo run --release --example update_tool -- keygen ~/aqua-keys/recovery
```

Each command writes `aqua-update-<id>.key` (base64 PKCS#8, file mode 600) and prints the
public key and key id. Then:

1. Put both public keys in `src/update/keys.rs` as
   `("release <id>", "<public key>")` and `("recovery <id>", "<public key>")`.
2. Save the release key's contents as the `AQUA_UPDATE_SIGNING_KEY` secret.
3. Commit `keys.rs`. Only the public keys go into the commit.

**Before the first public release is the only time you can replace both keys freely.**
After that, every installed copy trusts only the keys it was built with.

### Backup

Keep **two offline copies of each private key**. For example, one on an encrypted USB
stick and one in a password manager (as a secure note).

* Without the release key you can still publish with the recovery key.
* Without **both**, installed copies can no longer be updated automatically. Users would
  have to download a new installer by hand.

### Rotation and recovery

**Routine rotation** (or a leaked release key):

1. Generate a new release key.
2. Ship one release, signed with the **old** release key (or with the recovery key if the
   old one leaked), whose `keys.rs` contains the new key and still contains the recovery
   key.
3. Once that version is out, update the secret to the new key.
4. Remove the old key from `keys.rs` in a later release.

**Release key lost:**

1. Generate a new release key and put it in `keys.rs` (keep the recovery key).
2. Sign that one release with the recovery key: temporarily set the
   `AQUA_UPDATE_SIGNING_KEY` secret to the recovery key's contents, push the tag, then
   change the secret to the new release key.
3. Generate a new recovery key in a later release in the same way.

**Release key leaked:** do the same as for a lost key, and do it immediately. Someone who
holds the leaked key could sign a malicious update. They would still need to get it served
from this repository's releases, which needs access to your GitHub account.

**Both keys lost:**

1. Generate new keys.
2. Publish a release with the new `keys.rs`.
3. Tell users to install that version manually from the Releases page.

---

## 4. Making a release (owner's instruction required)

```bash
# 1. describe the changes under "## Unreleased" at the top of CHANGELOG.md
# 2. prepare (local only: bumps the version, dates the changelog, runs the tests,
#    commits "Release vX.Y.Z" and creates an annotated tag)
scripts/release.sh prepare minor               # or patch / major / 1.4.0
scripts/release.sh prepare 1.4.0 --title "Short name"
# 3. publish — only when the owner has said to release this version
scripts/release.sh push v1.4.0
# 4. follow the workflow and check the published files
scripts/release.sh status v1.4.0
```

After `push`, the Release workflow takes about 15–25 minutes. A successful release has
these assets:

| Asset | Purpose |
|---|---|
| `AquaGlass-Setup-X.Y.Z-x64.exe` | installer (first install, upgrades, used by the updater) |
| `AquaGlass-Setup-X.Y.Z-x64.exe.sig` | its signature |
| `latest.json`, `latest.json.sig` | signed update manifest the app reads |
| `aqua-glass-X.Y.Z-windows-x64.zip` | portable build |
| `SHA256SUMS.txt` | checksums |

**If the workflow fails**, nothing is published (at most an unpublished draft remains;
delete it on the Releases page).

1. Fix the cause on the branch.
2. Delete the tag: `git push origin :refs/tags/vX.Y.Z` and `git tag -d vX.Y.Z`.
3. Prepare again.

Never reuse a version number that installed copies have already seen.

**Building locally** without publishing:

```bash
cargo build --release --target x86_64-pc-windows-gnu
scripts/build-installer.sh
```

`scripts/build-installer.sh` needs NSIS 3 (`apt-get install nsis`, or makensis.exe on
Windows) and produces `dist/AquaGlass-Setup-<version>-x64.exe`.
`scripts/package-windows.sh` does the build and creates both the installer and the zip.

### Testing an update before releasing it

Any HTTP server on your own machine can stand in for GitHub:

```bash
AQUA_UPDATE_SIGNING_KEY=$(cat ~/aqua-keys/release/aqua-update-<id>.key) \
  cargo run --release --example update_tool -- release 1.4.0 dist/AquaGlass-Setup-1.4.0-x64.exe \
  http://127.0.0.1:8765 notes.md /tmp/srv
cp dist/AquaGlass-Setup-1.4.0-x64.exe /tmp/srv/ && (cd /tmp/srv && python3 -m http.server 8765)
```

On the test PC, set `AQUA_GLASS_UPDATE_URL=http://127.0.0.1:8765` before you start an
older installed Aqua Glass.

* Plain HTTP is accepted **only** for 127.0.0.1 / localhost.
* Without the variable, the app always uses the GitHub URL.

---

## 5. Private repositories

Release files in a **private** repository can only be downloaded with a GitHub token.

**Never** compile a personal access token (or any token) into Aqua Glass. Every copy of
the exe would contain it, and anyone could extract it and get access to the repository.

If the source code has to become private, the free and secure option is:

1. Create a second, **public** repository that holds only releases (for example
   `Cricket312/aqua-glass-releases`, with no code).
2. In `release.yml`, publish to that repository:
   * use `gh release create --repo Cricket312/aqua-glass-releases …`;
   * provide a fine-grained token limited to that one repository, stored as an Actions
     secret.
3. In `src/update/mod.rs`, set `REPO` to that repository.

The app keeps working without any token. Signatures still protect the files, because the
release repository is only a download location.

---

## 6. The installer

**Where things go**

* Program files: `%LOCALAPPDATA%\Programs\Aqua Glass` by default. The user can choose
  another folder.
* The installer is per-user and needs no administrator rights.

**What it registers**

* Start menu shortcut (on by default) and desktop shortcut (optional).
* Uninstall entry in *Settings → Apps → Installed apps* (`HKCU`), with version, size and
  publisher.

**User data is separate**

* Settings, caches, themes, radio history and learned preferences are in
  `%APPDATA%\AquaGlass`.
* Sign-ins are in Windows Credential Manager.

**Upgrades** keep all of that data.

* The exe is replaced atomically: written as `.new`, the old exe is kept as `.old` until
  the new one is in place, and restored on failure.
* Installing an older version over a newer one asks first (interactive) or is refused
  (silent, exit code 3).

**Portable copies**

* When the installer starts from, or is pointed at (`/PORTABLEDIR="..."`), a portable
  copy (`portable.txt` + `data\`), the portable data is **copied** to `%APPDATA%`. Nothing
  is overwritten, and the portable folder is left as a backup.
* If `%APPDATA%\AquaGlass` already has settings, they are kept and the portable data is
  not copied. A portable folder you install *over* then stays portable, so it keeps using
  its own data.

**Uninstall**

* Removes the program files, shortcuts, registry entries and the autostart entry.
* User data is **kept** unless the user ticks *"Also delete my Aqua Glass data and saved
  sign-ins"* (silent: `uninstall.exe /S /REMOVEDATA`).

**Command line**

```
AquaGlass-Setup-X.Y.Z-x64.exe [/S] [/D=C:\path\without\quotes]   (/D must be last)
  /UPDATE /WAITPID=<pid> /RELAUNCH      used by the in-app updater
  /PORTABLEDIR="C:\old\portable"        import a portable copy's data
exit codes: 0 ok · 1 cancelled · 2 aborted · 3 downgrade refused · 4 Aqua Glass still running
            · 5 cannot create the folder · 6 cannot replace the exe (old version restored)
```
