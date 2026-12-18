//! Git CLI runner and parsers. Git is always driven through argv vectors, never a shell
//! (the one exception is `shell`, for command lines the user types themselves).

pub mod ai;
pub mod askpass;
pub mod bisect;
pub mod blobs;
pub mod branches;
pub mod commit_tools;
pub mod config_layers;
pub mod conflicts;
pub mod custom;
pub mod diff;
pub mod editors;
pub mod history;
pub mod history_edit;
pub mod hosting;
pub mod ignore;
pub mod inspect;
pub mod locate;
pub mod merge;
pub mod patch;
pub mod pr_media;
pub mod pulls;
pub mod rebase;
pub mod remote;
pub mod repo;
pub mod runner;
pub mod shell;
pub mod stack;
pub mod stash;
pub mod status;
pub mod submodules;
pub mod tags;
pub mod undo;
pub mod worktrees;

pub use repo::Repo;
pub use runner::{Askpass, Git, OpControl, Output};
