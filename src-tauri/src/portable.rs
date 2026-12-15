//! Portable layout: everything the app writes lives in `data/` next to the executable, so the folder
//! can be copied or deleted as a unit. That covers the settings files, the WebView2 profile (which
//! holds the UI settings in `localStorage`), the window geometry and the temp files.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewWindow, WebviewWindowBuilder, WindowEvent};

/// Overrides the data folder (useful for tests and for keeping the executable on a read-only share).
const ENV_DATA_DIR: &str = "LAZIER_GIT_DATA_DIR";
const WINDOW_FILE: &str = "window.json";

pub fn resolve_data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os(ENV_DATA_DIR).filter(|d| !d.is_empty()) {
        return PathBuf::from(d);
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|d| d.join("data")))
        .unwrap_or_else(|| PathBuf::from("data"))
}

/// Create the folder layout and prove it is writable, so a read-only location fails loudly at
/// startup instead of silently losing settings later.
pub fn prepare(dir: &Path) -> Result<(), String> {
    let fail = |e: std::io::Error| {
        format!(
            "LazierGit keeps its settings in {} but cannot write there ({e}).\n\nMove the LazierGit folder to a location you can write to.",
            dir.display()
        )
    };
    for sub in ["webview", "tmp"] {
        std::fs::create_dir_all(dir.join(sub)).map_err(fail)?;
    }
    let probe = dir.join(".write-test");
    std::fs::write(&probe, b"").map_err(fail)?;
    let _ = std::fs::remove_file(probe);
    Ok(())
}

/// Send temp files (rebase scripts, commit messages) to `data/tmp`. Call before any other thread starts.
pub fn redirect_temp(dir: &Path) {
    let tmp = dir.join("tmp");
    std::env::set_var("TMP", &tmp);
    std::env::set_var("TEMP", &tmp);
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
struct WindowState {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    maximized: bool,
}

fn load(dir: &Path) -> Option<WindowState> {
    serde_json::from_str(&std::fs::read_to_string(dir.join(WINDOW_FILE)).ok()?).ok()
}

fn save(w: &WebviewWindow, dir: &Path) {
    if w.is_minimized().unwrap_or(false) {
        return;
    }
    let state = if w.is_maximized().unwrap_or(false) {
        // Keep the restored geometry so un-maximizing next time lands somewhere sensible.
        let prev = load(dir).unwrap_or(WindowState {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            maximized: true,
        });
        WindowState {
            maximized: true,
            ..prev
        }
    } else {
        let (Ok(pos), Ok(size)) = (w.outer_position(), w.inner_size()) else {
            return;
        };
        WindowState {
            x: pos.x,
            y: pos.y,
            width: size.width,
            height: size.height,
            maximized: false,
        }
    };
    if let Ok(json) = serde_json::to_string(&state) {
        let _ = std::fs::write(dir.join(WINDOW_FILE), json);
    }
}

/// Save the main window's geometry when the app exits without the window being closed.
pub fn save_main_window(app: &AppHandle, dir: &Path) {
    if let Some(w) = app.get_webview_window("main") {
        save(&w, dir);
    }
}

fn restore(w: &WebviewWindow, dir: &Path) {
    let Some(s) = load(dir) else { return };
    if s.width >= 400 && s.height >= 300 {
        let _ = w.set_size(PhysicalSize::new(s.width, s.height));
        // Only reuse the position if it is still on a connected monitor; otherwise stay centred.
        let visible = w
            .available_monitors()
            .map(|ms| {
                ms.iter().any(|m| {
                    let (p, z) = (m.position(), m.size());
                    s.x > p.x - 64
                        && s.x < p.x + z.width as i32 - 64
                        && s.y > p.y - 64
                        && s.y < p.y + z.height as i32 - 64
                })
            })
            .unwrap_or(false);
        if visible {
            let _ = w.set_position(PhysicalPosition::new(s.x, s.y));
        }
    }
    if s.maximized {
        let _ = w.maximize();
    }
}

/// Build the main window from `tauri.conf.json` with its WebView2 profile inside the data folder.
/// The config entry has `create: false`, because a config-created window would use `%LOCALAPPDATA%`.
pub fn create_main_window(app: &AppHandle, dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let cfg = app
        .config()
        .app
        .windows
        .first()
        .cloned()
        .ok_or("no window is configured")?;
    let window = WebviewWindowBuilder::from_config(app, &cfg)?
        .data_directory(dir.join("webview"))
        .visible(false)
        .build()?;
    restore(&window, dir);
    window.show()?;
    let (w, dir) = (window.clone(), dir.to_path_buf());
    window.on_window_event(move |e| {
        if matches!(e, WindowEvent::CloseRequested { .. }) {
            save(&w, &dir);
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepare_creates_the_layout_and_rejects_unwritable_paths() {
        let base = std::env::temp_dir().join(format!("lazier-git-portable-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("data");
        prepare(&data).unwrap();
        assert!(data.join("webview").is_dir() && data.join("tmp").is_dir());
        assert!(!data.join(".write-test").exists());

        // A file where the folder should be cannot be created.
        let blocked = base.join("blocked");
        std::fs::write(&blocked, "x").unwrap();
        assert!(prepare(&blocked.join("data")).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn window_state_round_trips_and_ignores_garbage() {
        let dir = std::env::temp_dir().join(format!("lazier-git-winstate-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(load(&dir), None);
        std::fs::write(dir.join(WINDOW_FILE), "{ nope").unwrap();
        assert_eq!(load(&dir), None);
        let s = WindowState {
            x: -8,
            y: 10,
            width: 1360,
            height: 860,
            maximized: true,
        };
        std::fs::write(dir.join(WINDOW_FILE), serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(load(&dir), Some(s));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
