use gt_core::{AppError, AppResult};
use std::path::{Path, PathBuf};

/// Minimum supported git version (plan 4.1); newer flags are feature-gated.
pub const MIN_VERSION: (u32, u32) = (2, 30);

/// Find the git executable: explicit override, `PATH`, then standard install dirs.
pub fn find_git(override_path: Option<&Path>) -> AppResult<PathBuf> {
    if let Some(p) = override_path {
        return if p.is_file() {
            Ok(p.to_path_buf())
        } else {
            Err(AppError::GitNotFound)
        };
    }
    let exe = if cfg!(windows) { "git.exe" } else { "git" };
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let c = dir.join(exe);
            if c.is_file() {
                return Ok(c);
            }
        }
    }
    let mut fallbacks: Vec<PathBuf> = Vec::new();
    if cfg!(windows) {
        for var in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            if let Some(base) = std::env::var_os(var) {
                let base = PathBuf::from(base);
                fallbacks.push(base.join("Git").join("cmd").join(exe));
                fallbacks.push(base.join("Programs").join("Git").join("cmd").join(exe));
            }
        }
    } else {
        fallbacks.extend(["/usr/bin/git", "/usr/local/bin/git", "/opt/homebrew/bin/git"].map(PathBuf::from));
    }
    fallbacks.into_iter().find(|p| p.is_file()).ok_or(AppError::GitNotFound)
}

/// Parse the output of `git --version`, e.g. `git version 2.53.0.windows.1`.
pub fn parse_version(s: &str) -> Option<(u32, u32, u32)> {
    let v = s.trim().strip_prefix("git version ")?;
    let mut it = v.split(|c: char| !c.is_ascii_digit()).filter(|p| !p.is_empty());
    let major = it.next()?.parse().ok()?;
    let minor = it.next()?.parse().ok()?;
    let patch = it.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    Some((major, minor, patch))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_windows_version() {
        assert_eq!(parse_version("git version 2.53.0.windows.1\n"), Some((2, 53, 0)));
    }

    #[test]
    fn parses_short_version() {
        assert_eq!(parse_version("git version 2.30"), Some((2, 30, 0)));
        assert_eq!(parse_version("nope"), None);
    }
}
