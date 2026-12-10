//! How this copy is installed, starting the verified installer, and the helpers the
//! installer and uninstaller call (`--import-portable`, `--remove-user-data`).
//!
//! The installer is the same `AquaGlass-Setup-<version>-x64.exe` a new user runs: in
//! update mode (`/S /UPDATE`) it waits for this process to exit, replaces the files in
//! place, keeps every setting, and starts Aqua Glass again when asked (`/RELAUNCH`).

use std::path::{Path, PathBuf};

/// Marker written by the installer next to the exe (the uninstaller).
pub const UNINSTALLER: &str = "uninstall.exe";

pub fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(Path::to_path_buf)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// Installed by the setup program into this folder.
    Installed(PathBuf),
    /// Run from an unpacked zip (data in `%APPDATA%`, or beside the exe with
    /// `portable.txt`). Updating installs Aqua Glass properly and brings the data over.
    Portable(PathBuf),
    /// A development build (not Windows, or no exe path).
    Development,
}

pub fn kind() -> Kind {
    kind_of(exe_dir())
}

pub fn kind_of(dir: Option<PathBuf>) -> Kind {
    match dir {
        Some(d) if !cfg!(windows) => {
            let _ = d;
            Kind::Development
        }
        Some(d) if d.join(UNINSTALLER).exists() => Kind::Installed(d),
        Some(d) => Kind::Portable(d),
        None => Kind::Development,
    }
}

/// Command line for the installer (raw: NSIS wants `/D=` unquoted and last).
pub fn installer_args(kind: &Kind, pid: u32, relaunch: bool) -> Option<String> {
    match kind {
        Kind::Installed(dir) => Some(format!("/S /UPDATE /WAITPID={pid}{} /D={}", if relaunch { " /RELAUNCH" } else { "" }, dir.display())),
        // interactive: the user sees the normal setup, with the data import pre-filled
        Kind::Portable(dir) => Some(format!("/WAITPID={pid} /PORTABLEDIR=\"{}\"", dir.display())),
        Kind::Development => None,
    }
}

/// Start the installer detached from this process.
pub fn launch(installer: &Path, kind: &Kind, relaunch: bool) -> anyhow::Result<()> {
    let Some(args) = installer_args(kind, std::process::id(), relaunch) else {
        anyhow::bail!("Installing updates is only available in the Windows app (this is a development build).");
    };
    log::info!("starting installer {} {args}", installer.display());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        std::process::Command::new(installer).raw_arg(&args).creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP).spawn()?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = installer;
        anyhow::bail!("Installing updates is only available on Windows.")
    }
}

/// Delete downloads that are no longer useful: installers for this version or older,
/// and unfinished downloads of versions that are already installed.
pub fn cleanup(dir: &Path, current: &str) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let Ok(cur) = semver::Version::parse(current) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let v = name.strip_prefix("AquaGlass-Setup-").and_then(|r| r.split("-x64.exe").next()).and_then(|v| semver::Version::parse(v).ok());
        match v {
            Some(v) if v <= cur => {
                let _ = std::fs::remove_file(e.path());
            }
            Some(_) => {}
            None => {
                // stray files (not ours) are left alone
            }
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Import {
    Copied(usize),
    /// The target already has settings; nothing was overwritten.
    TargetHasData,
    NoPortableData,
}

/// Copy a portable copy's data folder (`<dir>\data`) into `target` — only when the
/// target has no settings yet, so an existing installation is never overwritten. The
/// portable folder is left untouched (it stays as a backup).
pub fn import_portable(portable_dir: &Path, target: &Path) -> std::io::Result<Import> {
    let src = portable_dir.join("data");
    if !src.join("settings.toml").is_file() {
        return Ok(Import::NoPortableData);
    }
    if let (Ok(a), Ok(b)) = (src.canonicalize(), target.canonicalize()) {
        if a == b {
            return Err(std::io::Error::other("the portable data folder is the import target"));
        }
    }
    if target.join("settings.toml").exists() {
        return Ok(Import::TargetHasData);
    }
    let n = copy_tree(&src, target)?;
    Ok(Import::Copied(n))
}

fn copy_tree(src: &Path, dst: &Path) -> std::io::Result<usize> {
    std::fs::create_dir_all(dst)?;
    let mut n = 0;
    for e in std::fs::read_dir(src)? {
        let e = e?;
        let to = dst.join(e.file_name());
        let ft = e.file_type()?;
        if ft.is_dir() {
            n += copy_tree(&e.path(), &to)?;
        } else if ft.is_file() && !to.exists() {
            std::fs::copy(e.path(), &to)?;
            n += 1;
        }
    }
    Ok(n)
}

/// `aqua-glass.exe --import-portable <folder>` (run by the installer as the user).
/// The target is always the installed location (`util::installed_data_dir`), even when
/// this exe sits in the portable folder itself and would otherwise use its `data` folder.
/// Exit code: 0 copied, 2 kept existing data, 3 no portable data found, 1 error.
pub fn import_portable_cli(dir: Option<&str>) -> i32 {
    let Some(dir) = dir else {
        eprintln!("usage: aqua-glass --import-portable <portable folder>");
        return 1;
    };
    let target = crate::util::installed_data_dir();
    let log_line = |s: &str| log_line(&target, s);
    let code = match import_portable(Path::new(dir.trim_matches('"')), &target) {
        Ok(Import::Copied(n)) => {
            log_line(&format!("imported {n} files from the portable copy in {dir}"));
            0
        }
        Ok(Import::TargetHasData) => {
            log_line(&format!("kept the existing data in {}; the portable data in {dir} was not copied", target.display()));
            2
        }
        Ok(Import::NoPortableData) => {
            log_line(&format!("no portable data (data\\settings.toml) in {dir}"));
            3
        }
        Err(e) => {
            log_line(&format!("importing portable data failed: {e}"));
            1
        }
    };
    repair_autostart();
    code
}

/// Point the "Start with Windows" entry at this exe if it pointed elsewhere (e.g. at
/// a portable copy before installing).
pub fn repair_autostart() {
    if crate::winint::autostart_enabled() {
        let _ = crate::winint::set_autostart(true);
    }
}

/// `aqua-glass.exe --remove-user-data --confirm` (run by the uninstaller only when the
/// user ticked "Also remove my data"): deletes settings, library cache, history,
/// learned preferences, downloads, the saved sign-ins in Credential Manager and the
/// autostart entry.
pub fn remove_user_data_cli(confirmed: bool) -> i32 {
    if !confirmed {
        eprintln!("refusing without --confirm");
        return 1;
    }
    use crate::security::keys::*;
    for k in [SPOTIFY_REFRESH, SPOTIFY_WEBAPI_REFRESH, YOUTUBE_REFRESH, YOUTUBE_CLIENT_SECRET, LASTFM_API_KEY, SOLOIST_API_KEY] {
        crate::security::delete(k);
    }
    let _ = crate::winint::set_autostart(false);
    let mut ok = true;
    let data = crate::util::data_dir();
    if data.exists() && std::fs::remove_dir_all(&data).is_err() {
        ok = false;
    }
    if let Some(d) = directories::ProjectDirs::from("", "", "AquaGlass") {
        // %APPDATA%\AquaGlass and %LOCALAPPDATA%\AquaGlass (parents of config/cache)
        for p in [d.config_dir().parent().map(Path::to_path_buf), d.cache_dir().parent().map(Path::to_path_buf)].into_iter().flatten() {
            if p.file_name().is_some_and(|n| n == "AquaGlass") && p.exists() && std::fs::remove_dir_all(&p).is_err() {
                ok = false;
            }
        }
    }
    if ok {
        0
    } else {
        1
    }
}

fn log_line(dir: &Path, s: &str) {
    println!("{s}");
    let p = dir.join("install.log");
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "{} {s}", crate::util::fmt_unix(crate::util::now_unix()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("aqua-install-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn portable_data_is_imported_once_and_never_overwrites() {
        let root = tmp("import");
        let portable = root.join("portable");
        std::fs::create_dir_all(portable.join("data/library/local")).unwrap();
        std::fs::write(portable.join("data/settings.toml"), "version = 2\n[audio]\neq_preset = \"Rock\"\n").unwrap();
        std::fs::write(portable.join("data/library/local/index.json"), "{}").unwrap();
        std::fs::write(portable.join("data/history.json"), "[]").unwrap();
        let target = root.join("appdata");
        assert_eq!(import_portable(&portable, &target).unwrap(), Import::Copied(3));
        assert_eq!(std::fs::read_to_string(target.join("settings.toml")).unwrap(), std::fs::read_to_string(portable.join("data/settings.toml")).unwrap());
        assert!(target.join("library/local/index.json").exists());
        assert!(portable.join("data/settings.toml").exists(), "the portable copy stays as a backup");
        // a second import (or an existing installation) never overwrites
        std::fs::write(target.join("settings.toml"), "changed").unwrap();
        assert_eq!(import_portable(&portable, &target).unwrap(), Import::TargetHasData);
        assert_eq!(std::fs::read_to_string(target.join("settings.toml")).unwrap(), "changed");
        assert_eq!(import_portable(&root.join("nothing"), &target).unwrap(), Import::NoPortableData);
        // importing a portable folder into its own data folder is refused, not "kept"
        assert!(import_portable(&portable, &portable.join("data")).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cleanup_removes_only_installed_or_older_installers() {
        let d = tmp("cleanup");
        for n in ["AquaGlass-Setup-1.1.0-x64.exe", "AquaGlass-Setup-1.2.0-x64.exe", "AquaGlass-Setup-1.3.0-x64.exe", "AquaGlass-Setup-1.3.0-x64.exe.part", "AquaGlass-Setup-1.0.0-x64.exe.part", "notes.txt"] {
            std::fs::write(d.join(n), "x").unwrap();
        }
        cleanup(&d, "1.2.0");
        let mut left: Vec<String> = std::fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["AquaGlass-Setup-1.3.0-x64.exe", "AquaGlass-Setup-1.3.0-x64.exe.part", "notes.txt"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn installer_command_lines() {
        let inst = Kind::Installed(PathBuf::from(r"C:\Users\A B\AppData\Local\Programs\Aqua Glass"));
        assert_eq!(installer_args(&inst, 42, true).unwrap(), r"/S /UPDATE /WAITPID=42 /RELAUNCH /D=C:\Users\A B\AppData\Local\Programs\Aqua Glass");
        assert_eq!(installer_args(&inst, 42, false).unwrap(), r"/S /UPDATE /WAITPID=42 /D=C:\Users\A B\AppData\Local\Programs\Aqua Glass");
        assert_eq!(installer_args(&Kind::Portable(PathBuf::from(r"D:\Tools\aqua")), 7, true).unwrap(), r#"/WAITPID=7 /PORTABLEDIR="D:\Tools\aqua""#);
        assert_eq!(installer_args(&Kind::Development, 1, true), None);
    }

    #[test]
    fn install_kind_detection() {
        let d = tmp("kind");
        if cfg!(windows) {
            assert_eq!(kind_of(Some(d.clone())), Kind::Portable(d.clone()));
            std::fs::write(d.join(UNINSTALLER), "").unwrap();
            assert_eq!(kind_of(Some(d.clone())), Kind::Installed(d.clone()));
        } else {
            assert_eq!(kind_of(Some(d.clone())), Kind::Development);
        }
        assert_eq!(kind_of(None), Kind::Development);
        let _ = std::fs::remove_dir_all(&d);
    }
}
