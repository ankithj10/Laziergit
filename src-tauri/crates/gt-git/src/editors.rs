//! Opening a file in the user's editor, at a line when the editor supports it. Only the presets below
//! can be launched: the webview names a preset and a repository-relative path, never a command line.

use crate::repo::Repo;
use gt_core::{AppError, AppResult, EditorPreset};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

struct Preset {
    id: &'static str,
    label: &'static str,
    /// Executable names tried in order (Windows launchers are often `.cmd` files).
    exes: &'static [&'static str],
    /// Argument templates; `{path}` and `{line}` are substituted.
    args: &'static [&'static str],
}

const PRESETS: &[Preset] = &[
    Preset {
        id: "vscode",
        label: "Visual Studio Code",
        exes: &["code.cmd", "code"],
        args: &["--goto", "{path}:{line}"],
    },
    Preset {
        id: "vscode-insiders",
        label: "VS Code Insiders",
        exes: &["code-insiders.cmd", "code-insiders"],
        args: &["--goto", "{path}:{line}"],
    },
    Preset {
        id: "cursor",
        label: "Cursor",
        exes: &["cursor.cmd", "cursor"],
        args: &["--goto", "{path}:{line}"],
    },
    Preset {
        id: "sublime",
        label: "Sublime Text",
        exes: &["subl.exe", "subl"],
        args: &["{path}:{line}"],
    },
    Preset {
        id: "notepad++",
        label: "Notepad++",
        exes: &["notepad++.exe", "notepad++"],
        args: &["-n{line}", "{path}"],
    },
    Preset {
        id: "idea",
        label: "IntelliJ IDEA",
        exes: &["idea64.exe", "idea.cmd", "idea"],
        args: &["--line", "{line}", "{path}"],
    },
    Preset {
        id: "zed",
        label: "Zed",
        exes: &["zed.exe", "zed"],
        args: &["{path}:{line}"],
    },
    Preset {
        id: "notepad",
        label: "Notepad",
        exes: &["notepad.exe"],
        args: &["{path}"],
    },
];

/// The system default application for the file type.
pub const DEFAULT_ID: &str = "default";

/// Find `name` on `PATH` (honouring `PATHEXT` on Windows) without involving a shell.
pub fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let exts: Vec<String> = if cfg!(windows) && Path::new(name).extension().is_none() {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".EXE;.CMD;.BAT".into())
            .split(';')
            .map(|e| e.to_ascii_lowercase())
            .filter(|e| !e.is_empty())
            .collect()
    } else {
        Vec::new()
    };
    for dir in std::env::split_paths(&path) {
        let plain = dir.join(name);
        if plain.is_file() {
            return Some(plain);
        }
        for e in &exts {
            let p = dir.join(format!("{name}{e}"));
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

pub fn presets() -> Vec<EditorPreset> {
    let mut v: Vec<EditorPreset> = PRESETS
        .iter()
        .map(|p| EditorPreset {
            id: p.id.into(),
            label: p.label.into(),
            available: p.exes.iter().any(|e| which(e).is_some()),
        })
        .collect();
    v.push(EditorPreset {
        id: DEFAULT_ID.into(),
        label: "System default".into(),
        available: true,
    });
    v
}

/// Build the argument list for a preset. Pure so it can be tested without launching anything.
/// Without a line, `{path}:{line}` degrades to the bare path and flag/number pairs are dropped.
pub fn build_args(preset: &str, path: &str, line: Option<u32>) -> Option<Vec<String>> {
    let p = PRESETS.iter().find(|x| x.id == preset)?;
    let mut out = Vec::new();
    let mut i = 0;
    while i < p.args.len() {
        let tpl = p.args[i];
        match line {
            Some(l) => out.push(tpl.replace("{path}", path).replace("{line}", &l.to_string())),
            None if tpl == "{path}:{line}" => out.push(path.to_string()),
            None if tpl.contains("{line}") => {}
            // A bare flag such as `--line` whose value (the next template) is the line number.
            None if p.args.get(i + 1).is_some_and(|n| *n == "{line}") => i += 1,
            None => out.push(tpl.replace("{path}", path)),
        }
        i += 1;
    }
    Some(out)
}

/// A repository-relative path that stays inside the repository once symlinks are resolved.
pub fn resolve_in_repo(root: &Path, rel: &str) -> AppResult<PathBuf> {
    let bad = rel.is_empty()
        || rel.contains('\0')
        || rel.starts_with('-')
        || Path::new(rel).is_absolute()
        || rel.replace('\\', "/").split('/').any(|s| s == "..");
    if bad {
        return Err(AppError::InvalidArgument(format!("invalid path: {rel:?}")));
    }
    let full = root.join(rel);
    let canon = full
        .canonicalize()
        .map_err(|_| AppError::InvalidArgument(format!("{rel} does not exist in the working tree")))?;
    let canon_root = root.canonicalize().map_err(|e| AppError::Unknown(e.to_string()))?;
    if !canon.starts_with(&canon_root) {
        return Err(AppError::InvalidArgument(format!(
            "{rel} resolves outside the repository"
        )));
    }
    Ok(canon)
}

/// Strip the `\\?\` prefix canonicalize adds on Windows; editors do not all understand it.
fn plain(p: &Path) -> String {
    let s = p.display().to_string();
    s.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(s)
}

impl Repo {
    pub fn open_in_editor(&self, preset: &str, rel_path: &str, line: Option<u32>) -> AppResult<()> {
        let full = plain(&resolve_in_repo(&self.root, rel_path)?);
        if preset == DEFAULT_ID {
            return open_default(&full);
        }
        let p = PRESETS
            .iter()
            .find(|x| x.id == preset)
            .ok_or_else(|| AppError::InvalidArgument(format!("unknown editor preset: {preset}")))?;
        let args = build_args(preset, &full, line.filter(|l| *l > 0)).expect("preset exists");
        let exe = p
            .exes
            .iter()
            .find_map(|e| which(e))
            .ok_or_else(|| AppError::InvalidArgument(format!("{} was not found on PATH", p.label)))?;
        let mut cmd = Command::new(exe);
        cmd.args(&args)
            .current_dir(&self.root)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| AppError::Unknown(format!("could not start {}: {e}", p.label)))?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }
}

/// Open a file with the operating system's default application.
pub fn open_default(full: &str) -> AppResult<()> {
    let mut cmd;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd = Command::new("rundll32.exe");
        cmd.args(["url.dll,FileProtocolHandler", full])
            .creation_flags(0x0800_0000);
    }
    #[cfg(target_os = "macos")]
    {
        cmd = Command::new("open");
        cmd.arg(full);
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        cmd = Command::new("xdg-open");
        cmd.arg(full);
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let mut child = cmd
        .spawn()
        .map_err(|e| AppError::Unknown(format!("could not open the file: {e}")))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_numbers_are_placed_per_editor() {
        assert_eq!(
            build_args("vscode", "/r/a.rs", Some(7)).unwrap(),
            ["--goto", "/r/a.rs:7"]
        );
        assert_eq!(build_args("vscode", "/r/a.rs", None).unwrap(), ["--goto", "/r/a.rs"]);
        assert_eq!(build_args("notepad++", "/r/a.rs", Some(3)).unwrap(), ["-n3", "/r/a.rs"]);
        assert_eq!(build_args("notepad++", "/r/a.rs", None).unwrap(), ["/r/a.rs"]);
        assert_eq!(
            build_args("idea", "/r/a.rs", Some(9)).unwrap(),
            ["--line", "9", "/r/a.rs"]
        );
        assert_eq!(build_args("idea", "/r/a.rs", None).unwrap(), ["/r/a.rs"]);
        assert!(build_args("rm", "x", None).is_none());
    }

    #[test]
    fn paths_must_stay_inside_the_repository() {
        let dir = std::env::temp_dir().join(format!("lazier-git-editor-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub").join("a.txt"), "x").unwrap();
        assert!(resolve_in_repo(&dir, "sub/a.txt").is_ok());
        for bad in ["", "../x", "sub/../../x", "-e", "sub/missing.txt"] {
            assert!(resolve_in_repo(&dir, bad).is_err(), "{bad:?}");
        }
        #[cfg(windows)]
        assert!(resolve_in_repo(&dir, "C:\\Windows\\notepad.exe").is_err());
        #[cfg(unix)]
        assert!(resolve_in_repo(&dir, "/etc/passwd").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_preset_list_always_offers_the_system_default() {
        let p = presets();
        assert!(p.iter().any(|e| e.id == DEFAULT_ID && e.available));
        assert!(p.iter().any(|e| e.id == "vscode"));
    }
}
