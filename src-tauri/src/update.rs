//! Self-update from GitHub releases. A release is `LazierGit-portable.zip` plus `SHA256SUMS.txt`
//! (see `.github/workflows/ci.yml`). Only the executable is taken out of the zip and swapped in, so the
//! `data` folder beside it is never touched.
//!
//! Downloads go through the `curl` and `tar` that ship with Windows. Nothing here takes a URL or a path
//! from the webview.

use gt_core::brand::{DISPLAY_NAME, RELEASE_REPO};
use gt_core::{AppError, AppResult, UpdateInfo};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

const ZIP_ASSET: &str = "LazierGit-portable.zip";
const SUMS_ASSET: &str = "SHA256SUMS.txt";
/// The executable's path inside the zip.
const ZIP_EXE: &str = "LazierGit/LazierGit.exe";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

/// Debug builds are not replaced (that would overwrite a `cargo` output), and releases are Windows only.
fn can_install() -> bool {
    cfg!(windows) && !cfg!(debug_assertions)
}

fn failed(msg: impl Into<String>) -> AppError {
    AppError::Unknown(msg.into())
}

/// Windows' own copy, so a different `curl` or `tar` on `PATH` (Git ships both) is never picked up.
fn system_tool(name: &str) -> PathBuf {
    match std::env::var_os("SystemRoot") {
        Some(root) if cfg!(windows) => PathBuf::from(root).join("System32").join(format!("{name}.exe")),
        _ => PathBuf::from(name),
    }
}

fn run(mut cmd: Command) -> AppResult<Vec<u8>> {
    cmd.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = cmd
        .output()
        .map_err(|e| failed(format!("could not start a system tool: {e}")))?;
    if !out.status.success() {
        return Err(failed(String::from_utf8_lossy(&out.stderr).trim().to_string()));
    }
    Ok(out.stdout)
}

fn curl(current: &str, max_seconds: u32) -> Command {
    let mut cmd = Command::new(system_tool("curl"));
    // `-q` must come first: it stops a user's `.curlrc` from changing what is requested.
    cmd.args(["-q", "--fail", "--silent", "--show-error", "--location"])
        .args([
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "15",
        ])
        .args(["--max-time", &max_seconds.to_string()])
        .args(["--user-agent", &format!("{DISPLAY_NAME}/{current}")]);
    cmd
}

fn latest_release(current: &str) -> AppResult<Release> {
    let mut cmd = curl(current, 30);
    cmd.args(["--header", "Accept: application/vnd.github+json"])
        .arg(format!("https://api.github.com/repos/{RELEASE_REPO}/releases/latest"));
    let body = run(cmd).map_err(|e| failed(format!("could not reach GitHub: {e}")))?;
    serde_json::from_slice(&body).map_err(|e| failed(format!("unexpected answer from GitHub: {e}")))
}

fn release_version(tag: &str) -> AppResult<Version> {
    Version::parse(tag.strip_prefix('v').unwrap_or(tag)).map_err(|_| failed(format!("unexpected release tag: {tag}")))
}

fn describe(current: &str, tag: &str) -> AppResult<UpdateInfo> {
    let latest = release_version(tag)?;
    let running = Version::parse(current).map_err(|e| failed(format!("unexpected app version: {e}")))?;
    Ok(UpdateInfo {
        current: current.to_string(),
        available: latest > running,
        latest: latest.to_string(),
        can_install: can_install(),
    })
}

pub fn check(current: &str) -> AppResult<UpdateInfo> {
    describe(current, &latest_release(current)?.tag_name)
}

/// The download link for a release file, accepted only if it points at this project's releases.
fn asset_url<'a>(release: &'a Release, name: &str) -> AppResult<&'a str> {
    let prefix = format!("https://github.com/{RELEASE_REPO}/releases/download/");
    release
        .assets
        .iter()
        .find(|a| a.name == name && a.browser_download_url.starts_with(&prefix))
        .map(|a| a.browser_download_url.as_str())
        .ok_or_else(|| failed(format!("the release has no {name}")))
}

/// The hash `sha256sum` recorded for `name`.
fn expected_hash(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, file) = line.trim().split_once(char::is_whitespace)?;
        (file.trim().trim_start_matches('*') == name && hash.len() == 64).then(|| hash.to_ascii_lowercase())
    })
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// `name` beside `exe`, e.g. `LazierGit.exe` + `.old`.
fn sibling(exe: &Path, suffix: &str) -> PathBuf {
    let mut name = exe.file_name().map(OsString::from).unwrap_or_default();
    name.push(suffix);
    exe.with_file_name(name)
}

/// Put `new_exe` where `exe` is. Windows lets a running executable be renamed but not overwritten, so
/// the current one is moved aside and removed on the next start (see `cleanup`).
fn swap_in(new_exe: &Path, exe: &Path) -> AppResult<()> {
    let cannot = |e: std::io::Error| {
        failed(format!(
            "could not replace {}: {e}. Check that the folder is writable.",
            exe.display()
        ))
    };
    // Copy next to the target first: `new_exe` may be on another drive, and a rename cannot cross drives.
    let staged = sibling(exe, ".new");
    std::fs::copy(new_exe, &staged).map_err(cannot)?;
    let mut old = sibling(exe, ".old");
    if old.exists() && std::fs::remove_file(&old).is_err() {
        // Still running as another window: leave it and use a different name.
        old = sibling(exe, &format!(".old-{}", std::process::id()));
    }
    if let Err(e) = std::fs::rename(exe, &old) {
        let _ = std::fs::remove_file(&staged);
        return Err(cannot(e));
    }
    if let Err(e) = std::fs::rename(&staged, exe) {
        let _ = std::fs::rename(&old, exe);
        let _ = std::fs::remove_file(&staged);
        return Err(cannot(e));
    }
    Ok(())
}

fn download_and_swap(current: &str, release: &Release, work: &Path, exe: &Path) -> AppResult<()> {
    let zip = work.join(ZIP_ASSET);
    let mut sums = curl(current, 30);
    sums.arg(asset_url(release, SUMS_ASSET)?);
    let sums = run(sums).map_err(|e| failed(format!("could not download the checksums: {e}")))?;
    let expected = expected_hash(&String::from_utf8_lossy(&sums), ZIP_ASSET)
        .ok_or_else(|| failed(format!("{SUMS_ASSET} does not list {ZIP_ASSET}")))?;

    let mut get = curl(current, 600);
    get.arg("--output").arg(&zip).arg(asset_url(release, ZIP_ASSET)?);
    run(get).map_err(|e| failed(format!("could not download the update: {e}")))?;
    let bytes = std::fs::read(&zip).map_err(|e| failed(format!("could not read the download: {e}")))?;
    if sha256_hex(&bytes) != expected {
        return Err(failed(
            "the download does not match its checksum, so it was not installed",
        ));
    }

    let mut unzip = Command::new(system_tool("tar"));
    unzip.arg("-xf").arg(&zip).arg("-C").arg(work).arg(ZIP_EXE);
    run(unzip).map_err(|e| failed(format!("could not unpack the update: {e}")))?;
    swap_in(&work.join(ZIP_EXE), exe)
}

/// Download the latest release and put its executable in place of `exe`. `version` is what the user
/// agreed to install; a release published since then is refused.
pub fn install(current: &str, version: &str, data_dir: &Path, exe: &Path) -> AppResult<()> {
    if !can_install() {
        return Err(failed("updates can only be installed in a Windows release build"));
    }
    let release = latest_release(current)?;
    let info = describe(current, &release.tag_name)?;
    if !info.available || info.latest != version {
        return Err(failed("the latest release has changed; check for updates again"));
    }
    let work = data_dir.join("tmp").join(format!("update-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| failed(format!("could not create {}: {e}", work.display())))?;
    let result = download_and_swap(current, &release, &work, exe);
    let _ = std::fs::remove_dir_all(&work);
    result
}

/// Remove what an earlier update left beside `exe`. Returns false while something is still locked.
fn remove_leftovers(exe: &Path) -> bool {
    let (Some(dir), Some(name)) = (exe.parent(), exe.file_name().and_then(|n| n.to_str())) else {
        return true;
    };
    let (old, new) = (format!("{name}.old"), format!("{name}.new"));
    let Ok(entries) = std::fs::read_dir(dir) else {
        return true;
    };
    let mut clean = true;
    for entry in entries.flatten() {
        let file = entry.file_name();
        if file.to_str().is_some_and(|f| f.starts_with(&old) || f == new) {
            clean &= std::fs::remove_file(entry.path()).is_ok();
        }
    }
    clean
}

/// Called at startup, off the main thread: right after a restart the previous process may still be
/// exiting and holding its executable.
pub fn cleanup() {
    std::thread::spawn(|| {
        let Ok(exe) = std::env::current_exe() else { return };
        for _ in 0..10 {
            if remove_leftovers(&exe) {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lazier-git-update-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn only_a_higher_release_is_offered() {
        assert!(describe("0.1.2", "v0.1.3").unwrap().available);
        assert!(describe("0.9.0", "v0.10.0").unwrap().available);
        assert!(!describe("0.1.2", "v0.1.2").unwrap().available);
        assert!(!describe("0.2.0", "v0.1.9").unwrap().available);
        assert!(describe("0.1.2", "nightly").is_err());
    }

    #[test]
    fn assets_must_come_from_this_projects_releases() {
        let release = |url: &str| Release {
            tag_name: "v1.0.0".into(),
            assets: vec![Asset {
                name: ZIP_ASSET.into(),
                browser_download_url: url.into(),
            }],
        };
        let ours = format!("https://github.com/{RELEASE_REPO}/releases/download/v1.0.0/{ZIP_ASSET}");
        assert_eq!(asset_url(&release(&ours), ZIP_ASSET).unwrap(), ours);
        assert!(asset_url(&release("https://example.com/x.zip"), ZIP_ASSET).is_err());
        assert!(asset_url(&release(&ours), SUMS_ASSET).is_err());
    }

    #[test]
    fn reads_the_hash_from_sha256sum_output() {
        let hash = sha256_hex(b"abc");
        assert_eq!(hash, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let sums = format!("{hash}  {ZIP_ASSET}\n");
        assert_eq!(expected_hash(&sums, ZIP_ASSET), Some(hash.clone()));
        assert_eq!(expected_hash(&format!("{hash} *{ZIP_ASSET}"), ZIP_ASSET), Some(hash));
        assert_eq!(expected_hash(&sums, "other.zip"), None);
        assert_eq!(expected_hash("abc  LazierGit-portable.zip", ZIP_ASSET), None);
    }

    #[test]
    fn swapping_replaces_only_the_executable_and_cleanup_removes_the_old_one() {
        let dir = scratch("swap");
        let exe = dir.join("LazierGit.exe");
        std::fs::write(&exe, "old").unwrap();
        std::fs::create_dir_all(dir.join("data")).unwrap();
        std::fs::write(dir.join("data").join("settings"), "mine").unwrap();
        let new = dir.join("download.bin");
        std::fs::write(&new, "new").unwrap();

        swap_in(&new, &exe).unwrap();
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(sibling(&exe, ".old")).unwrap(), "old");

        assert!(remove_leftovers(&exe));
        assert!(!sibling(&exe, ".old").exists() && !sibling(&exe, ".new").exists());
        assert!(exe.exists());
        assert_eq!(
            std::fs::read_to_string(dir.join("data").join("settings")).unwrap(),
            "mine"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_swap_leaves_the_executable_alone() {
        let dir = scratch("fail");
        let exe = dir.join("LazierGit.exe");
        std::fs::write(&exe, "old").unwrap();
        assert!(swap_in(&dir.join("missing"), &exe).is_err());
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "old");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
