//! Reflog reading and the undo/redo timeline (plan 4.6, lazygit's strategy).
//!
//! Undo returns HEAD to the state before the newest action that has not already been undone;
//! redo reverses the newest undo. Our own moves are written to the reflog with a recognisable
//! action prefix, so the timeline is reconstructed from git's data and survives restarts.
//! Working-tree edits, stashes, pushes and branch creation are not in the HEAD reflog and are
//! therefore not undoable here (LG section 7).

use crate::repo::Repo;
use gt_core::{brand, AppError, AppResult, ReflogEntry, UndoState};

const SCAN_LIMIT: u32 = 500;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Target {
    /// `reset --keep <oid>`: move HEAD (and the branch) there, preserving uncommitted work.
    Reset(String),
    /// Switch to a branch, or detach at a commit if no such branch exists.
    Checkout(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Step {
    description: String,
    target: Target,
}

fn kind_of(message: &str) -> &'static str {
    if message.starts_with(brand::UNDO_REFLOG_ACTION) {
        "undo"
    } else if message.starts_with(brand::REDO_REFLOG_ACTION) {
        "redo"
    } else {
        "action"
    }
}

pub fn parse_reflog(raw: &str) -> Vec<ReflogEntry> {
    raw.lines()
        .enumerate()
        .filter_map(|(i, line)| {
            let f: Vec<&str> = line.split('\x1f').collect();
            if f.len() < 3 {
                return None;
            }
            // `%gd` with `--date=unix` reads `HEAD@{1700000000}`.
            let time = f[1]
                .rsplit_once("@{")
                .and_then(|(_, t)| t.trim_end_matches('}').parse().ok())
                .unwrap_or(0);
            Some(ReflogEntry {
                index: i as u32,
                oid: f[0].to_string(),
                message: f[2].to_string(),
                time,
                kind: kind_of(f[2]).to_string(),
            })
        })
        .collect()
}

fn is_rebase_end(m: &str) -> bool {
    m.starts_with("rebase") && (m.contains("(finish)") || m.contains("(abort)"))
}

/// Index of the last (oldest) reflog entry that belongs to the action at `k`.
/// A rebase writes one entry per replayed commit; it undoes as a unit back to its start.
fn span_end(entries: &[ReflogEntry], k: usize) -> usize {
    if is_rebase_end(&entries[k].message) {
        if let Some(off) = entries[k + 1..]
            .iter()
            .position(|e| e.message.starts_with("rebase") && e.message.contains("(start)"))
        {
            return k + 1 + off;
        }
    }
    k
}

fn plan_undo(entries: &[ReflogEntry]) -> Option<Step> {
    let mut net = 0i32; // undone actions still to be skipped, as seen walking from newest to oldest
    let mut k = 0;
    while k < entries.len() {
        let e = &entries[k];
        match e.kind.as_str() {
            "undo" => net += 1,
            "redo" => net -= 1,
            _ => {
                let end = span_end(entries, k);
                if net > 0 {
                    net -= 1;
                    k = end + 1;
                    continue;
                }
                let description = format!("Undo “{}”", e.message);
                if let Some(rest) = e.message.strip_prefix("checkout: moving from ") {
                    let from = rest.rsplit_once(" to ")?.0;
                    return Some(Step {
                        description,
                        target: Target::Checkout(from.to_string()),
                    });
                }
                let before = entries.get(end + 1)?;
                return Some(Step {
                    description,
                    target: Target::Reset(before.oid.clone()),
                });
            }
        }
        k += 1;
    }
    None
}

fn plan_redo(entries: &[ReflogEntry]) -> Option<Step> {
    let mut pending = 0i32;
    for (k, e) in entries.iter().enumerate() {
        match e.kind.as_str() {
            "redo" => pending += 1,
            "undo" if pending > 0 => pending -= 1,
            "undo" => {
                // The action that was undone: the nearest older entry that is not an undo/redo marker.
                let original = entries[k + 1..].iter().find(|x| x.kind == "action");
                let description = format!("Redo “{}”", original.map_or("", |o| o.message.as_str()));
                // `git switch` leaves a bare marker; a reset adds git's own detail ("updating HEAD").
                let switch_type = e.message.trim() == brand::UNDO_REFLOG_ACTION;
                if switch_type {
                    let rest = original?.message.strip_prefix("checkout: moving from ")?;
                    let to = rest.rsplit_once(" to ")?.1;
                    return Some(Step {
                        description,
                        target: Target::Checkout(to.to_string()),
                    });
                }
                let before = entries.get(k + 1)?;
                return Some(Step {
                    description,
                    target: Target::Reset(before.oid.clone()),
                });
            }
            _ => return None, // a newer action invalidates the redo chain
        }
    }
    None
}

impl Repo {
    pub fn reflog(&self, limit: u32) -> AppResult<Vec<ReflogEntry>> {
        let n = format!("-n{}", limit.clamp(1, 5000));
        let out = self.git.read(
            &self.root,
            [
                "reflog",
                "show",
                "HEAD",
                n.as_str(),
                "--date=unix",
                "--format=%H%x1f%gd%x1f%gs",
            ],
        )?;
        Ok(parse_reflog(&out.stdout_str()))
    }

    pub fn undo_state(&self) -> AppResult<UndoState> {
        // An unborn branch has no HEAD reflog; that is simply nothing to undo.
        let entries = self.reflog(SCAN_LIMIT).unwrap_or_default();
        Ok(UndoState {
            undo: plan_undo(&entries).map(|s| s.description),
            redo: plan_redo(&entries).map(|s| s.description),
        })
    }

    pub fn undo(&self) -> AppResult<()> {
        let entries = self.reflog(SCAN_LIMIT)?;
        let step = plan_undo(&entries).ok_or_else(|| AppError::InvalidArgument("nothing to undo".into()))?;
        self.run_step(&step, brand::UNDO_REFLOG_ACTION)
    }

    pub fn redo(&self) -> AppResult<()> {
        let entries = self.reflog(SCAN_LIMIT)?;
        let step = plan_redo(&entries).ok_or_else(|| AppError::InvalidArgument("nothing to redo".into()))?;
        self.run_step(&step, brand::REDO_REFLOG_ACTION)
    }

    fn run_step(&self, step: &Step, action: &str) -> AppResult<()> {
        if let Some(op) = self.operation() {
            return Err(AppError::InvalidArgument(format!(
                "finish or abort the {op} operation first"
            )));
        }
        let env = [("GIT_REFLOG_ACTION", action)];
        match &step.target {
            Target::Reset(oid) => {
                self.backup_head();
                self.git
                    .write_env(&self.root, ["reset", "--keep", oid.as_str()], &env)
                    .map(|_| ())
            }
            Target::Checkout(name) => {
                let is_branch = self
                    .git
                    .read(
                        &self.root,
                        ["rev-parse", "-q", "--verify", &format!("refs/heads/{name}")],
                    )
                    .is_ok();
                if is_branch {
                    self.git
                        .write_env(&self.root, ["switch", name.as_str()], &env)
                        .map(|_| ())
                } else {
                    self.git
                        .write_env(&self.root, ["switch", "--detach", name.as_str()], &env)
                        .map(|_| ())
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Newest first, like `git reflog`; oids are the entry's own index for readability.
    fn log(msgs: &[&str]) -> Vec<ReflogEntry> {
        let n = msgs.len();
        msgs.iter()
            .enumerate()
            .map(|(i, m)| ReflogEntry {
                index: i as u32,
                oid: format!("o{}", n - i),
                message: m.to_string(),
                time: 0,
                kind: kind_of(m).to_string(),
            })
            .collect()
    }

    #[test]
    fn undo_goes_to_the_state_before_the_newest_action() {
        let l = log(&["commit: two", "commit: one", "commit (initial): zero"]);
        assert_eq!(plan_undo(&l).unwrap().target, Target::Reset("o2".into()));
        assert_eq!(plan_redo(&l), None);
    }

    #[test]
    fn nothing_to_undo_for_the_first_commit() {
        assert_eq!(plan_undo(&log(&["commit (initial): zero"])), None);
    }

    #[test]
    fn repeated_undo_walks_back_and_redo_walks_forward() {
        // two actions, then one undo: next undo targets the earlier action; redo returns to the tip.
        let l = log(&[
            "lazier-git-undo: updating HEAD",
            "commit: b",
            "commit: a",
            "commit (initial): z",
        ]);
        assert_eq!(plan_undo(&l).unwrap().target, Target::Reset("o1".into()));
        assert_eq!(plan_redo(&l).unwrap().target, Target::Reset("o3".into()));
        // After redoing, undo targets "b" again and there is nothing left to redo.
        let l = log(&[
            "lazier-git-redo: updating HEAD",
            "lazier-git-undo: updating HEAD",
            "commit: b",
            "commit: a",
            "commit (initial): z",
        ]);
        assert_eq!(plan_undo(&l).unwrap().target, Target::Reset("o2".into()));
        assert_eq!(plan_redo(&l), None);
    }

    #[test]
    fn a_new_action_clears_redo() {
        let l = log(&[
            "commit: c",
            "lazier-git-undo: updating HEAD",
            "commit: b",
            "commit (initial): z",
        ]);
        assert_eq!(plan_redo(&l), None);
    }

    #[test]
    fn checkout_undo_and_redo_use_branch_names() {
        let l = log(&["checkout: moving from main to feat", "commit: a"]);
        assert_eq!(plan_undo(&l).unwrap().target, Target::Checkout("main".into()));
        let l = log(&["lazier-git-undo", "checkout: moving from main to feat", "commit: a"]);
        assert_eq!(plan_redo(&l).unwrap().target, Target::Checkout("feat".into()));
        // The undone checkout is skipped, and the commit below it is the first one: nothing earlier to return to.
        assert_eq!(plan_undo(&l), None);
    }

    #[test]
    fn a_rebase_undoes_as_one_step() {
        let l = log(&[
            "rebase (finish): returning to refs/heads/x",
            "rebase (pick): two",
            "rebase (pick): one",
            "rebase (start): checkout main",
            "commit: before",
            "commit (initial): z",
        ]);
        // State before the rebase started is the "commit: before" entry (index 4, o2).
        assert_eq!(plan_undo(&l).unwrap().target, Target::Reset("o2".into()));
        // Once undone, the next undo must skip the whole rebase, not its pick entries.
        let mut l2 = vec![ReflogEntry {
            kind: "undo".into(),
            message: "lazier-git-undo: updating HEAD".into(),
            ..l[0].clone()
        }];
        l2.extend(l);
        assert_eq!(plan_undo(&l2).unwrap().description, "Undo “commit: before”");
    }

    #[test]
    fn parses_reflog_lines() {
        let e =
            parse_reflog("abc\x1fHEAD@{1700000000}\x1fcommit: hi\ndef\x1fHEAD@{5}\x1flazier-git-undo: updating HEAD\n");
        assert_eq!(e[0].time, 1_700_000_000);
        assert_eq!((e[0].kind.as_str(), e[1].kind.as_str()), ("action", "undo"));
    }
}
