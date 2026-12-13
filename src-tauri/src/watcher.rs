//! Filesystem watcher: debounced, maps changed paths to the state slices to refetch (plan 4.2).

use gt_core::{AppError, AppResult, ChangeScope, RepoChanged};
use notify::RecursiveMode;
use notify_debouncer_mini::{new_debouncer, DebounceEventResult, Debouncer};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::Emitter;

pub struct RepoWatcher {
    _debouncer: Debouncer<notify::RecommendedWatcher>,
}

impl RepoWatcher {
    /// `ignore` is the app's own data folder: it can sit inside the watched repository (a portable
    /// build run from a checkout) and the WebView2 profile there is written constantly.
    pub fn start(app: tauri::AppHandle, key: String, root: &Path, ignore: &Path) -> AppResult<Self> {
        Self::start_with(key, root, ignore, move |change| {
            let _ = app.emit("repo://changed", change);
        })
    }

    /// Watch `root` and report each debounced batch of changes through `on_change`.
    pub fn start_with(
        key: String,
        root: &Path,
        ignore: &Path,
        on_change: impl Fn(RepoChanged) + Send + 'static,
    ) -> AppResult<Self> {
        let ignore = normalize(ignore);
        let revision = Arc::new(AtomicU32::new(0));
        let root_buf: PathBuf = root.to_path_buf();
        let git_dir = root_buf.join(".git");

        let mut debouncer = new_debouncer(Duration::from_millis(800), move |res: DebounceEventResult| {
            let Ok(events) = res else { return };
            let mut scopes: Vec<ChangeScope> = Vec::new();
            for ev in &events {
                // classify is allocation-free and drops most noise, so run it before the normalising check.
                let classified = classify(&git_dir, &ev.path);
                if classified.is_empty() || is_under(&ev.path, &ignore) {
                    continue;
                }
                for s in classified {
                    if !scopes.contains(&s) {
                        scopes.push(s);
                    }
                }
            }
            if scopes.is_empty() {
                return;
            }
            let revision = revision.fetch_add(1, Ordering::SeqCst) + 1;
            on_change(RepoChanged {
                root: key.clone(),
                revision,
                scopes,
            });
        })
        .map_err(|e| AppError::Unknown(format!("watcher: {e}")))?;

        debouncer
            .watcher()
            .watch(root, RecursiveMode::Recursive)
            .map_err(|e| AppError::Unknown(format!("watcher: {e}")))?;
        Ok(RepoWatcher { _debouncer: debouncer })
    }
}

/// Lower-case, forward-slash spelling with any `\\?\` prefix removed, so paths from git, the OS and
/// the watcher compare equal.
fn normalize(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/").to_lowercase();
    s.strip_prefix("//?/").map(str::to_string).unwrap_or(s)
}

fn is_under(path: &Path, dir: &str) -> bool {
    let p = normalize(path);
    p == dir || p.strip_prefix(dir).is_some_and(|rest| rest.starts_with('/'))
}

/// Which state slices does a change to `path` affect? Empty means "ignore".
fn classify(git_dir: &Path, path: &Path) -> Vec<ChangeScope> {
    if let Ok(rel) = path.strip_prefix(git_dir) {
        let first = rel
            .components()
            .next()
            .and_then(|c| c.as_os_str().to_str())
            .unwrap_or("");
        let name = rel.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name.ends_with(".lock") {
            return vec![];
        }
        return match first {
            "index" => vec![ChangeScope::Status],
            "HEAD" | "MERGE_HEAD" | "CHERRY_PICK_HEAD" | "REVERT_HEAD" | "rebase-merge" | "rebase-apply"
            | "BISECT_LOG" => {
                vec![ChangeScope::Status, ChangeScope::Refs, ChangeScope::Log]
            }
            "refs" | "packed-refs" => {
                let stash = rel.starts_with("refs/stash") || rel.starts_with("refs\\stash");
                if stash {
                    vec![ChangeScope::Stash]
                } else {
                    vec![ChangeScope::Refs, ChangeScope::Log]
                }
            }
            _ => vec![],
        };
    }
    // Working-tree change. Skip dependency/build directories that are almost always ignored;
    // full .gitignore awareness is a later refinement. Only components below the repo root count,
    // so a checkout that itself lives under e.g. `build/` is still watched.
    let below_root = git_dir
        .parent()
        .and_then(|root| path.strip_prefix(root).ok())
        .unwrap_or(path);
    let noisy = below_root.components().any(|c| {
        matches!(
            c.as_os_str().to_str(),
            Some(
                "node_modules"
                    | ".svelte-kit"
                    | "target"
                    | "dist"
                    | "build"
                    | ".next"
                    | "__pycache__"
                    | ".venv"
                    | "venv"
                    | ".cache"
                    | ".turbo"
                    | ".parcel-cache"
                    | ".gradle"
                    | ".nuxt"
                    | ".angular"
                    | "coverage"
                    | ".idea"
                    | ".vs"
                    | ".pytest_cache"
                    | ".mypy_cache"
            )
        )
    });
    if noisy {
        vec![]
    } else {
        vec![ChangeScope::Status]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// Real files, real watcher: the root is spelled with forward slashes, which is how
    /// `git rev-parse --show-toplevel` reports it on Windows.
    #[test]
    fn delivers_events_for_external_changes() {
        let dir = std::env::temp_dir().join(format!("lazier-git-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        let root = PathBuf::from(dir.display().to_string().replace('\\', "/"));
        let (tx, rx) = mpsc::channel();
        let _w = RepoWatcher::start_with("k".into(), &root, &dir.join("ignored"), move |c| {
            let _ = tx.send(c);
        })
        .unwrap();

        std::fs::write(dir.join("a.txt"), "x").unwrap();
        let got = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("working-tree change was not reported");
        assert!(got.scopes.contains(&ChangeScope::Status), "{got:?}");

        std::fs::write(dir.join(".git").join("index"), "x").unwrap();
        let got = rx
            .recv_timeout(Duration::from_secs(5))
            .expect(".git/index change was not reported");
        assert!(got.scopes.contains(&ChangeScope::Status), "{got:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_apps_own_data_folder_is_not_a_repository_change() {
        let data = normalize(Path::new(r"C:\Work\Repo\target\debug\data"));
        assert!(is_under(Path::new("C:/work/repo/target/debug/data/webview/x"), &data));
        assert!(is_under(Path::new(r"\\?\C:\Work\Repo\target\debug\data"), &data));
        assert!(!is_under(Path::new("C:/work/repo/target/debug/database/x"), &data));
        assert!(!is_under(Path::new("C:/work/repo/src/a.rs"), &data));
    }

    #[test]
    fn classifies_paths() {
        let g = Path::new("/r/.git");
        assert_eq!(classify(g, Path::new("/r/.git/index")), vec![ChangeScope::Status]);
        assert!(classify(g, Path::new("/r/.git/index.lock")).is_empty());
        assert!(classify(g, Path::new("/r/.git/objects/ab/cdef")).is_empty());
        assert_eq!(
            classify(g, Path::new("/r/.git/refs/heads/main")),
            vec![ChangeScope::Refs, ChangeScope::Log]
        );
        assert_eq!(classify(g, Path::new("/r/src/a.rs")), vec![ChangeScope::Status]);
        assert!(classify(g, Path::new("/r/node_modules/x/y.js")).is_empty());
        assert!(classify(g, Path::new("/r/target/debug/app.exe")).is_empty());
        assert!(classify(g, Path::new("/r/web/dist/index.js")).is_empty());
        assert!(classify(g, Path::new("/r/.venv/lib/x.py")).is_empty());
        // A repo that merely lives under a build-ish folder is still watched.
        let g = Path::new("/build/r/.git");
        assert_eq!(classify(g, Path::new("/build/r/src/a.rs")), vec![ChangeScope::Status]);
    }
}
