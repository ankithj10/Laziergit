//! Property tests for scripted interactive rebase against real git. Each commit touches its own file, so any
//! reordering, drop, squash or reword is conflict-free and the outcome can be predicted exactly:
//! the surviving files, the commit count, the backup ref, a clean state, and where stacked branches end up.

use gt_core::{TodoAction, TodoItem};
use gt_git::runner::CommandLog;
use gt_git::{Git, Repo};
use gt_testkit::Fixture;
use proptest::prelude::*;

const N: usize = 5;

fn action() -> impl Strategy<Value = TodoAction> {
    prop_oneof![
        3 => Just(TodoAction::Pick),
        1 => Just(TodoAction::Reword),
        1 => Just(TodoAction::Squash),
        1 => Just(TodoAction::Fixup),
        1 => Just(TodoAction::Drop),
    ]
}

/// A permutation of the N commits with an action each; the first commit that survives cannot meld into nothing.
fn plan() -> impl Strategy<Value = Vec<(usize, TodoAction)>> {
    (
        Just((0..N).collect::<Vec<_>>()).prop_shuffle(),
        proptest::collection::vec(action(), N),
    )
        .prop_map(|(order, mut acts)| {
            if let Some(first) = acts.iter_mut().find(|a| **a != TodoAction::Drop) {
                if matches!(first, TodoAction::Squash | TodoAction::Fixup) {
                    *first = TodoAction::Pick;
                }
            }
            order.into_iter().zip(acts).collect()
        })
}

fn file(i: usize) -> String {
    format!("f{i}.txt")
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 10, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn any_conflict_free_todo_has_the_predicted_outcome(plan in plan(), branch_at in 0..N - 1) {
        let f = Fixture::new();
        f.commit_file("base.txt", "base\n", "base");
        for i in 0..N {
            f.commit_file(&file(i), &format!("content {i}\n"), &format!("commit {i}"));
        }
        let oid = |rev: &str| f.git(&["rev-parse", rev]).trim().to_string();
        let commits: Vec<String> = (0..N).map(|i| oid(&format!("HEAD~{}", N - 1 - i))).collect();
        f.git(&["branch", "stacked", &commits[branch_at]]);
        let old_head = oid("HEAD");
        let old_branch = oid("stacked");

        let git = Git::new(None, CommandLog::default()).expect("git available");
        let repo = Repo::open(git, f.path()).expect("open repo");
        let items: Vec<TodoItem> = plan
            .iter()
            .map(|(i, a)| TodoItem {
                action: *a,
                oid: commits[*i].clone(),
                subject: String::new(),
                message: (*a == TodoAction::Reword).then(|| format!("reworded {i}")),
            })
            .collect();
        repo.rebase_interactive(&commits[0], &items).unwrap();

        // Clean and idle.
        let porcelain = f.git(&["status", "--porcelain"]);
        prop_assert_eq!(porcelain.trim(), "");
        prop_assert!(!f.path().join(".git/rebase-merge").exists());

        // Exactly the survivors' files remain, with their content.
        let kept: Vec<usize> = plan.iter().filter(|(_, a)| *a != TodoAction::Drop).map(|(i, _)| *i).collect();
        let mut want: Vec<String> = kept.iter().map(|i| file(*i)).chain(["base.txt".to_string()]).collect();
        want.sort();
        let mut have: Vec<String> = f.git(&["ls-tree", "--name-only", "HEAD"]).lines().map(String::from).collect();
        have.sort();
        prop_assert_eq!(have, want);
        for i in &kept {
            let c = std::fs::read_to_string(f.path().join(file(*i))).unwrap();
            prop_assert_eq!(c, format!("content {i}\n"));
        }

        // Squash and fixup meld into the commit before them.
        let melded = plan.iter().filter(|(_, a)| matches!(a, TodoAction::Squash | TodoAction::Fixup)).count();
        let commit_count = f.git(&["rev-list", "--count", "HEAD"]).trim().parse::<usize>().unwrap();
        prop_assert_eq!(commit_count, 1 + kept.len() - melded);

        // The old tip is recoverable.
        let backups = f.git(&["for-each-ref", "--format=%(objectname)", "refs/lazier-git/backup/"]);
        prop_assert!(backups.lines().any(|l| l == old_head), "no backup of {old_head}");

        // The stacked branch follows its commit, or stays put when that commit was dropped.
        let dropped = plan.iter().any(|(i, a)| *i == branch_at && *a == TodoAction::Drop);
        if dropped {
            prop_assert_eq!(oid("stacked"), old_branch);
        } else {
            prop_assert!(f.git(&["merge-base", "--is-ancestor", "stacked", "HEAD"]).is_empty());
            let tree = f.git(&["ls-tree", "--name-only", "stacked"]);
            prop_assert!(tree.lines().any(|l| l == file(branch_at)), "stacked lost its commit: {tree}");
        }

        // Without melding, every kept commit keeps (or gets) its subject.
        if melded == 0 {
            let subjects: Vec<String> = f.git(&["log", "--format=%s"]).lines().map(String::from).collect();
            for (i, a) in &plan {
                let expect = if *a == TodoAction::Reword { format!("reworded {i}") } else { format!("commit {i}") };
                prop_assert_eq!(subjects.contains(&expect), *a != TodoAction::Drop, "{} in {:?}", expect, subjects);
            }
        }
    }
}

/// Found by the property test: a squash that melds across a dropped commit used to leave the stacked
/// branch on the pre-squash commit, orphaned from the rewritten history.
#[test]
fn squash_across_a_drop_keeps_the_stacked_branch_attached() {
    let f = Fixture::new();
    f.commit_file("base.txt", "base\n", "base");
    for i in 0..N {
        f.commit_file(&file(i), &format!("content {i}\n"), &format!("commit {i}"));
    }
    let commits: Vec<String> = (0..N)
        .map(|i| f.git(&["rev-parse", &format!("HEAD~{}", N - 1 - i)]).trim().to_string())
        .collect();
    f.git(&["branch", "stacked", &commits[0]]);
    let git = Git::new(None, CommandLog::default()).expect("git available");
    let repo = Repo::open(git, f.path()).expect("open repo");
    let step = |i: usize, a: TodoAction| TodoItem {
        action: a,
        oid: commits[i].clone(),
        subject: String::new(),
        message: None,
    };
    let items = [
        step(1, TodoAction::Pick),
        step(0, TodoAction::Pick),
        step(2, TodoAction::Drop),
        step(4, TodoAction::Squash),
        step(3, TodoAction::Pick),
    ];
    repo.rebase_interactive(&commits[0], &items).unwrap();
    f.git(&["merge-base", "--is-ancestor", "stacked", "HEAD"]);
    assert!(
        f.git(&["ls-tree", "--name-only", "stacked"])
            .lines()
            .any(|l| l == "f4.txt"),
        "stacked holds the melded commit"
    );
}
