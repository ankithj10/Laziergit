use crate::repo::Repo;
use gt_core::{AppError, AppResult};
use std::io::Write;
use std::path::PathBuf;

/// The ignore pattern that matches exactly `path` (relative to the repository root): anchored with a
/// leading `/`, with the characters git treats specially escaped.
fn pattern_for(path: &str) -> AppResult<String> {
    let trimmed = path.trim_start_matches("./");
    if trimmed.is_empty()
        || trimmed.contains(['\0', '\n', '\r'])
        || trimmed.starts_with('/')
        || trimmed.split('/').any(|c| c == "..")
    {
        return Err(AppError::InvalidArgument(format!("invalid path: {path:?}")));
    }
    let mut out = String::from("/");
    for c in trimmed.chars() {
        if matches!(c, '*' | '?' | '[' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    // Trailing spaces would otherwise be dropped by git.
    if out.ends_with(' ') {
        out.pop();
        out.push_str("\\ ");
    }
    Ok(out)
}

impl Repo {
    /// Add `paths` to `.gitignore` at the repository root, or to `.git/info/exclude` when `local` is set
    /// (a private ignore list that is never committed). Patterns already present are not repeated.
    /// Ignoring a file that is already tracked has no effect until it is removed from the index.
    pub fn add_ignore(&self, paths: &[String], local: bool) -> AppResult<()> {
        let file: PathBuf = if local {
            let rel = self
                .git
                .read(&self.root, ["rev-parse", "--git-path", "info/exclude"])?
                .stdout_str();
            let p = PathBuf::from(rel.trim());
            if p.is_absolute() {
                p
            } else {
                self.root.join(p)
            }
        } else {
            self.root.join(".gitignore")
        };
        let existing = std::fs::read_to_string(&file).unwrap_or_default();
        let mut fresh = Vec::new();
        for path in paths {
            let pat = pattern_for(path)?;
            if !existing.lines().any(|l| l.trim_end() == pat) && !fresh.contains(&pat) {
                fresh.push(pat);
            }
        }
        if fresh.is_empty() {
            return Ok(());
        }
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|e| AppError::Unknown(format!("cannot create {}: {e}", dir.display())))?;
        }
        let mut text = String::new();
        if !existing.is_empty() && !existing.ends_with('\n') {
            text.push('\n');
        }
        for pat in fresh {
            text.push_str(&pat);
            text.push('\n');
        }
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&file)
            .and_then(|mut f| f.write_all(text.as_bytes()))
            .map_err(|e| AppError::Unknown(format!("cannot write {}: {e}", file.display())))
    }
}

#[cfg(test)]
mod tests {
    use super::pattern_for;

    #[test]
    fn anchors_and_escapes() {
        assert_eq!(pattern_for("src/a.rs").unwrap(), "/src/a.rs");
        assert_eq!(pattern_for("build/").unwrap(), "/build/");
        assert_eq!(pattern_for("#notes").unwrap(), "/#notes");
        assert_eq!(pattern_for("a*b").unwrap(), "/a\\*b");
        assert!(pattern_for("../x").is_err());
        assert!(pattern_for("").is_err());
    }
}
