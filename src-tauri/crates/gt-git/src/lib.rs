//! Git CLI runner and parsers. Git is always driven through argv vectors, never a shell
//! (the one exception is `shell`, for command lines the user types themselves).

pub mod askpass;
pub mod blobs;
pub mod custom;
pub mod editors;
pub mod hosting;
pub mod branches;
pub mod config_layers;
pub mod conflicts;
pub mod diff;
pub mod history;
pub mod history_edit;
pub mod ignore;
pub mod inspect;
pub mod bisect;
pub mod commit_tools;
pub mod worktrees;
pub mod locate;
pub mod rebase;
pub mod remote;
pub mod repo;
pub mod runner;
pub mod shell;
pub mod stack;
pub mod submodules;
pub mod undo;
pub mod stash;
pub mod status;
pub mod tags;
pub mod merge;
pub mod patch;

pub use repo::Repo;
pub use runner::{Askpass, Git, OpControl, Output};
