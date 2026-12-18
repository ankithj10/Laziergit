mod commands;
mod memory;
mod portable;
mod state;
mod update;
mod watcher;

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::time::Duration;
use tauri::{Emitter, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

/// A credential prompt nobody answers within this long is treated as cancelled.
const PROMPT_TIMEOUT: Duration = Duration::from_secs(300);

/// When git launches this executable as `GIT_ASKPASS`, act as the prompt helper instead of the app.
/// Returns the exit code if so. Must run before any window or runtime is created.
pub fn askpass_helper_mode() -> Option<i32> {
    std::env::var_os(gt_git::askpass::ENV_ADDR)?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    Some(gt_git::askpass::run_helper(&args))
}

fn start_askpass(app: &tauri::AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let next_id = AtomicU32::new(1);
    let handle = app.clone();
    let server = gt_git::askpass::Server::start(move |prompt| {
        let id = next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = mpsc::channel();
        handle.state::<state::AppState>().add_prompt(id, tx);
        let _ = handle.emit(
            "auth://prompt",
            gt_core::AuthPrompt {
                id,
                prompt: prompt.to_string(),
            },
        );
        let answer = rx.recv_timeout(PROMPT_TIMEOUT).ok().flatten();
        handle.state::<state::AppState>().answer_prompt(id, None); // drop the entry if it timed out
        answer
    })?;
    let helper = std::env::current_exe()?;
    app.state::<state::AppState>().set_askpass(gt_git::Askpass {
        helper,
        addr: server.addr,
        token: server.token,
    });
    Ok(())
}

pub fn run() {
    let data_dir = portable::resolve_data_dir();
    let prepared = portable::prepare(&data_dir);
    if prepared.is_ok() {
        portable::redirect_temp(&data_dir);
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(state::AppState::new(data_dir.clone()))
        .setup(move |app| {
            if let Err(msg) = prepared {
                app.dialog()
                    .message(&msg)
                    .title("LazierGit")
                    .kind(MessageDialogKind::Error)
                    .blocking_show();
                return Err(msg.into());
            }
            // Without the bridge, network commands still work; they just cannot prompt.
            if let Err(e) = start_askpass(app.handle()) {
                eprintln!("askpass bridge unavailable: {e}");
            }
            portable::create_main_window(app.handle(), &data_dir)?;
            update::cleanup();
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::open_repo,
            commands::init_repo,
            commands::get_status,
            commands::stage_paths,
            commands::unstage_paths,
            commands::create_commit,
            commands::command_log,
            commands::close_repo,
            memory::set_low_memory,
            commands::get_diff,
            commands::list_branches,
            commands::log_page,
            commands::nuke_working_tree,
            commands::commit_files,
            commands::amend_commit,
            commands::discard_paths,
            commands::checkout_branch,
            commands::create_branch,
            commands::delete_branch,
            commands::list_orphan_branches,
            commands::delete_branches,
            commands::rename_branch,
            commands::previous_branch,
            commands::set_branch_upstream,
            commands::delete_remote_branch,
            commands::add_ignore,
            commands::apply_selection,
            commands::rebase_onto,
            commands::rebase_action,
            commands::rebase_plan,
            commands::commit_message,
            commands::rebase_interactive,
            commands::rebase_plan_onto,
            commands::rebase_interactive_onto,
            commands::edit_commit,
            commands::create_fixup,
            commands::autosquash,
            commands::amend_old_commit,
            commands::cherry_pick,
            commands::blame_file,
            commands::bisect_state,
            commands::bisect_start,
            commands::bisect_mark,
            commands::bisect_reset,
            commands::compare_refs,
            commands::open_difftool,
            commands::rebase_onto_base,
            commands::move_commits_to_branch,
            commands::find_fixup_base,
            commands::set_commit_author,
            commands::add_co_author,
            commands::remove_from_commit,
            commands::move_patch,
            commands::list_worktrees,
            commands::add_worktree,
            commands::remove_worktree,
            commands::list_submodules,
            commands::add_submodule,
            commands::update_submodules,
            commands::sync_submodules,
            commands::remove_submodule,
            commands::list_stack,
            commands::push_stack,
            commands::revert_commits,
            commands::list_remotes,
            commands::add_remote,
            commands::remove_remote,
            commands::rename_remote,
            commands::set_remote_url,
            commands::fetch_one_remote,
            commands::list_remote_tags,
            commands::push_tag,
            commands::delete_remote_tag,
            commands::get_reflog,
            commands::undo_state,
            commands::repo_meta,
            commands::undo,
            commands::redo,
            commands::get_conflict,
            commands::resolve_conflict,
            commands::resolve_conflict_side,
            commands::resolve_deleted,
            commands::list_stashes,
            commands::list_tags,
            commands::stash_push,
            commands::stash_action,
            commands::stash_push_scoped,
            commands::stash_rename,
            commands::stash_branch,
            commands::create_tag,
            commands::delete_tag,
            commands::merge_branch,
            commands::abort_merge,
            commands::reset_to,
            commands::fetch_remote,
            commands::auto_fetch,
            commands::fetch_in_background,
            commands::pull_remote,
            commands::push_remote,
            commands::cancel_op,
            commands::run_shell,
            commands::auth_answer,
            commands::hosting_info,
            commands::open_hosting_link,
            commands::check_update,
            commands::install_update,
            commands::open_releases_page,
            commands::pr_state,
            commands::pr_cli_installed,
            commands::list_pull_requests,
            commands::pull_request_details,
            commands::pr_waiting,
            commands::pr_body,
            commands::pr_image,
            commands::prepare_pr_branch,
            commands::open_pull_request,
            commands::list_editors,
            commands::open_in_editor,
            commands::list_ai_providers,
            commands::suggest_commit_message,
            commands::blob_diff,
            commands::list_custom_commands,
            commands::config_layers,
            commands::save_config_layer,
            commands::remove_config_layer,
            commands::custom_commands_location,
            commands::repo_commands_source,
            commands::trust_repo_commands,
            commands::revoke_repo_commands,
            commands::preview_custom_command,
            commands::custom_menu_options,
            commands::run_custom_command,
        ])
        .run(tauri::generate_context!())
        .expect("error while running LazierGit");
}
