//! Property tests for everything that ingests bytes from git or the UI. `cargo-fuzz` needs a nightly
//! toolchain and libFuzzer, which is awkward on Windows; these run on stable in every `cargo test`:
//! arbitrary input never panics, and the parsers that have an inverse round-trip.

use gt_core::{ConflictSegment, HunkSelection, Resolution};
use gt_git::patch::{build_patch, parse_raw};
use gt_git::{
    bisect, branches, conflicts, diff, history, inspect, locate, remote, stash, status, submodules, tags, undo,
    worktrees,
};
use proptest::prelude::*;

/// Free text, text drawn from the tokens the parsers look for, and NUL/CR/tab-heavy text.
fn input() -> impl Strategy<Value = String> {
    let token = prop_oneof![
        Just("@@ -1,2 +1,3 @@".to_string()),
        Just("<<<<<<< ours\n".to_string()),
        Just("=======\n".to_string()),
        Just(">>>>>>> theirs\n".to_string()),
        Just("||||||| base\n".to_string()),
        Just("\u{1f}".to_string()),
        Just("\u{1e}".to_string()),
        Just("\0".to_string()),
        Just("\t".to_string()),
        Just("\r\n".to_string()),
        Just("\n".to_string()),
        Just("1 .M N... 100644 100644 100644 ".to_string()),
        Just("# branch.head main\n".to_string()),
        Just("worktree ".to_string()),
        Just("submodule.x.path\n".to_string()),
        Just("\\ No newline at end of file\n".to_string()),
        "[ -~]{0,12}",
    ];
    prop_oneof![
        any::<String>(),
        proptest::collection::vec(token, 0..40).prop_map(|v| v.concat()),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn line_parsers_never_panic(s in input()) {
        let _ = history::parse_log(&s);
        let _ = branches::parse(&s);
        let _ = stash::parse(&s);
        let _ = tags::parse(&s);
        let _ = undo::parse_reflog(&s);
        let _ = bisect::parse_log(&s);
        let _ = inspect::parse_blame(&s);
        let _ = remote::parse_remotes(&s);
        let _ = remote::parse_ls_remote(&s);
        let _ = locate::parse_version(&s);
        let _ = submodules::parse_gitmodules(&s);
        let _ = submodules::parse_status(&s);
        let _ = worktrees::parse_worktrees(&s, "C:/x");
        let _ = status::parse("C:/x", &s);
    }

    #[test]
    fn diff_conflict_and_patch_parsers_never_panic(s in input(), picks in proptest::collection::vec((0u32..4, 0u32..8), 0..6)) {
        let _ = diff::parse("f.txt", &s);
        let _ = conflicts::parse(&s);
        let hunks = parse_raw(&s);
        let sel: Vec<HunkSelection> = picks
            .iter()
            .map(|(h, l)| HunkSelection {
                header: hunks.get(*h as usize).map(|x| x.header.clone()).unwrap_or_default(),
                lines: vec![*l],
            })
            .collect();
        for reverse in [false, true] {
            let _ = build_patch("f.txt", &hunks, &sel, reverse);
        }
    }

    /// Markers rendered from segments parse back to the same segments, and "ours" for every block
    /// reproduces the concatenation of plain text and our sides.
    #[test]
    fn conflict_markers_round_trip(
        parts in proptest::collection::vec(
            prop_oneof![
                "[a-z ]{1,10}\n".prop_map(|t| ConflictSegment::Text { text: t }),
                ("[a-z ]{0,10}", "[a-z ]{0,10}", proptest::option::of("[a-z ]{0,10}")).prop_map(|(o, t, b)| {
                    let nl = |x: String| if x.is_empty() { x } else { x + "\n" };
                    ConflictSegment::Block {
                        ours: nl(o),
                        theirs: nl(t),
                        base: b.map(nl),
                        ours_label: "HEAD".into(),
                        theirs_label: "topic".into(),
                    }
                }),
            ],
            0..8,
        )
    ) {
        // Adjacent plain-text segments merge when parsed, so merge them in the expectation too.
        let mut expect: Vec<ConflictSegment> = Vec::new();
        for p in parts {
            match (&p, expect.last_mut()) {
                (ConflictSegment::Text { text }, Some(ConflictSegment::Text { text: prev })) => prev.push_str(text),
                _ => expect.push(p),
            }
        }
        let mut file = String::new();
        let mut ours_only = String::new();
        let mut blocks = 0;
        for s in &expect {
            match s {
                ConflictSegment::Text { text } => {
                    file.push_str(text);
                    ours_only.push_str(text);
                }
                ConflictSegment::Block { ours, theirs, base, .. } => {
                    blocks += 1;
                    file.push_str("<<<<<<< HEAD\n");
                    file.push_str(ours);
                    if let Some(b) = base {
                        file.push_str("||||||| merged common ancestors\n");
                        file.push_str(b);
                    }
                    file.push_str("=======\n");
                    file.push_str(theirs);
                    file.push_str(">>>>>>> topic\n");
                    ours_only.push_str(ours);
                }
            }
        }
        let parsed = conflicts::parse(&file).unwrap();
        prop_assert_eq!(&parsed, &expect);
        let resolved = conflicts::resolve(&parsed, &vec![Resolution::Ours; blocks]).unwrap();
        prop_assert_eq!(resolved, ours_only);
    }

    /// Whatever the selection, a built patch is internally consistent: each hunk header's counts match
    /// its body, selecting everything keeps every change, selecting nothing builds nothing.
    #[test]
    fn built_patches_have_consistent_hunk_counts(
        body in proptest::collection::vec((prop_oneof![Just(' '), Just('+'), Just('-')], "[a-z]{0,6}"), 1..24),
        chosen in proptest::collection::vec(any::<bool>(), 24),
        reverse in any::<bool>(),
    ) {
        let old_n = body.iter().filter(|(m, _)| *m != '+').count();
        let new_n = body.iter().filter(|(m, _)| *m != '-').count();
        let header = format!("@@ -1,{old_n} +1,{new_n} @@");
        let raw = format!(
            "--- a/f\n+++ b/f\n{header}\n{}",
            body.iter().map(|(m, t)| format!("{m}{t}\n")).collect::<String>()
        );
        let hunks = parse_raw(&raw);
        prop_assert_eq!(hunks.len(), 1);
        let changeable: Vec<u32> = body.iter().enumerate().filter(|(_, (m, _))| *m != ' ').map(|(i, _)| i as u32).collect();
        let picks: Vec<u32> = changeable.iter().copied().filter(|i| chosen[*i as usize]).collect();

        let none = build_patch("f", &hunks, &[HunkSelection { header: header.clone(), lines: vec![] }], reverse).unwrap();
        prop_assert!(none.is_none());

        let all = build_patch("f", &hunks, &[HunkSelection { header: header.clone(), lines: changeable.clone() }], reverse).unwrap();
        if changeable.is_empty() {
            prop_assert!(all.is_none());
        } else {
            // Everything selected: the patch body is the original hunk body.
            let p = all.unwrap();
            prop_assert!(p.ends_with(&raw[raw.find('\n').unwrap() + 1..].split_once('\n').unwrap().1.split_once('\n').unwrap().1.to_string()), "{p}");
        }

        if let Some(p) = build_patch("f", &hunks, &[HunkSelection { header, lines: picks }], reverse).unwrap() {
            let mut lines = p.lines().skip(2);
            let h = lines.next().unwrap();
            let counts: Vec<usize> = h
                .trim_start_matches("@@ -")
                .split(" @@")
                .next()
                .unwrap()
                .split(" +")
                .map(|part| part.split(',').nth(1).unwrap().parse().unwrap())
                .collect();
            let (mut o, mut n) = (0, 0);
            for l in lines {
                match l.chars().next() {
                    Some(' ') => { o += 1; n += 1; }
                    Some('-') => o += 1,
                    Some('+') => n += 1,
                    _ => {}
                }
            }
            prop_assert_eq!((o, n), (counts[0], counts[1]), "{}", p);
        }
    }
}
