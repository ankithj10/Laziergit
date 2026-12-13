//! Lets the webview give memory back while the window is hidden or minimized.
//!
//! WebView2 keeps its renderer, GPU and JavaScript heap at full size when nothing is on screen. Setting its
//! memory usage target to Low asks it to trim them; Normal restores the usual behaviour when the window returns.

/// Ask WebView2 to trim (`low`) or stop trimming its memory. A no-op on other platforms, and on a WebView2
/// runtime too old to know the setting.
#[tauri::command]
pub fn set_low_memory(window: tauri::WebviewWindow, low: bool) -> Result<(), String> {
    apply(&window, low)
}

#[cfg(windows)]
fn apply(window: &tauri::WebviewWindow, low: bool) -> Result<(), String> {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    };
    use windows_core::Interface;
    window
        .with_webview(move |wv| {
            let level = if low {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
            } else {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
            };
            // SAFETY: called on the main thread with the live controller Tauri hands out.
            unsafe {
                if let Ok(core) = wv.controller().CoreWebView2() {
                    if let Ok(core19) = core.cast::<ICoreWebView2_19>() {
                        let _ = core19.SetMemoryUsageTargetLevel(level);
                    }
                }
            }
        })
        .map_err(|e| e.to_string())
}

#[cfg(not(windows))]
fn apply(_: &tauri::WebviewWindow, _: bool) -> Result<(), String> {
    Ok(())
}
