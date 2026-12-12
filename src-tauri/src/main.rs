#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if let Some(code) = lazier_git::askpass_helper_mode() {
        std::process::exit(code);
    }
    lazier_git::run()
}
