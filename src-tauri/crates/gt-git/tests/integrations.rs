//! Hosting links, custom commands (with the trust model), blob diffs and editor paths against real git.

use gt_core::{CommandContext, DiffSpec, Selection};
use gt_git::custom::{digest, REPO_FILE};
use gt_git::runner::CommandLog;
use gt_git::{Git, OpControl, Repo};
use gt_testkit::Fixture;
use std::collections::HashMap;
use std::path::PathBuf;

fn open(f: &Fixture) -> Repo {
    let git = Git::new(None, CommandLog::default()).expect("git available");
    Repo::open(git, f.path()).expect("open repo")
}

/// Config files live next to the fixture so each test gets its own.
fn config(f: &Fixture) -> (PathBuf, PathBuf) {
    let dir = f.path().join(".git").join("lazier-git-test-config");
    std::fs::create_dir_all(&dir).unwrap();
    (dir.join("commands.json"), dir.join("trusted.json"))
}

#[test]
fn hosting_info_follows_the_branch_remote_and_default_branch() {
    let f = Fixture::new();
    f.commit_file("a.txt", "x\n", "init");
    f.git(&["remote", "add", "origin", "https://token@github.com/acme/widgets.git"]);
    f.git(&["remote", "add", "up", "git@gitlab.example.com:grp/sub/widgets.git"]);
    let repo = open(&f);

    let i = repo.hosting_info(Some("feat/a")).unwrap();
    assert_eq!((i.provider.as_str(), i.remote.as_str()), ("github", "origin"));
    assert_eq!(i.repo_url, "https://github.com/acme/widgets");
    assert!(!i.repo_url.contains("token"), "credentials must never reach a link");
    assert_eq!(
        i.pr_create_url.as_deref(),
        Some("https://github.com/acme/widgets/compare/feat/a?expand=1")
    );

    // A branch tracking another remote uses that remote, and the fetched default branch becomes the base.
    f.git(&["config", "branch.feat/a.remote", "up"]);
    f.git(&["update-ref", "refs/remotes/up/develop", "HEAD"]);
    f.git(&["symbolic-ref", "refs/remotes/up/HEAD", "refs/remotes/up/develop"]);
    let g = repo.hosting_info(Some("feat/a")).unwrap();
    assert_eq!(g.provider, "gitlab");
    assert!(g.pr_create_url.unwrap().ends_with("target_branch%5D=develop"));
}

#[test]
fn unknown_hosts_need_a_configured_provider() {
    let f = Fixture::new();
    f.commit_file("a.txt", "x\n", "init");
    f.git(&["remote", "add", "origin", "https://git.corp.example/team/app.git"]);
    let repo = open(&f);
    let err = repo.hosting_info(None).unwrap_err().to_string();
    assert!(err.contains("lazier-git.provider"), "{err}");
    f.git(&["config", "lazier-git.provider", "gitea"]);
    assert_eq!(repo.hosting_info(Some("x")).unwrap().provider, "gitea");
}

#[test]
fn a_repo_without_remotes_says_so() {
    let f = Fixture::new();
    f.commit_file("a.txt", "x\n", "init");
    assert!(open(&f)
        .hosting_info(None)
        .unwrap_err()
        .to_string()
        .contains("no remotes"));
}

fn write_repo_commands(f: &Fixture, body: &str) {
    f.write(REPO_FILE, body);
}

const ECHO_BRANCH: &str = r#"{"commands":[
  {"id":"show","title":"Show branch","context":"global","run":["git","rev-parse","--abbrev-ref","HEAD"]},
  {"id":"tagit","title":"Tag","context":"commits","run":["git","tag","{{name}}","{{commit}}"],
   "prompts":[{"kind":"input","name":"name","title":"Tag name"}]}
]}"#;

#[test]
fn repo_commands_are_inert_until_trusted_and_distrusted_when_edited() {
    let f = Fixture::new();
    f.commit_file("a.txt", "x\n", "init");
    write_repo_commands(&f, ECHO_BRANCH);
    let repo = open(&f);
    let (user, trust) = config(&f);

    let set = repo.custom_commands(&user, &trust);
    assert!(set.has_repo_file && !set.repo_trusted && set.repo.is_empty());
    let none = Selection::default();
    let no_answers = HashMap::new();
    let err = repo
        .run_custom(&user, &trust, "repo", "show", &none, &no_answers)
        .unwrap_err()
        .to_string();
    assert!(err.contains("not trusted"), "{err}");

    // Trusting needs the digest the user was shown.
    assert!(repo.trust_repo_commands(&trust, "deadbeef").is_err());
    repo.trust_repo_commands(&trust, &set.repo_digest).unwrap();
    let set = repo.custom_commands(&user, &trust);
    assert!(set.repo_trusted);
    assert_eq!(set.repo.len(), 2);
    assert_eq!(set.repo[1].context, CommandContext::Commits);
    let out = repo
        .run_custom(&user, &trust, "repo", "show", &none, &no_answers)
        .unwrap();
    assert_eq!((out.code, out.stdout.trim()), (0, "main"));

    // Editing the file (e.g. a pull brought a new version) revokes trust until it is reviewed again.
    write_repo_commands(&f, &ECHO_BRANCH.replace("Show branch", "Show the branch"));
    let set = repo.custom_commands(&user, &trust);
    assert!(set.has_repo_file && !set.repo_trusted && set.repo.is_empty());
    assert_ne!(set.repo_digest, digest(ECHO_BRANCH.as_bytes()));
}

#[test]
fn placeholders_prompts_and_selection_fill_the_argv_safely() {
    let f = Fixture::new();
    f.commit_file("a.txt", "x\n", "init");
    let head = f.git(&["rev-parse", "HEAD"]).trim().to_string();
    write_repo_commands(&f, ECHO_BRANCH);
    let repo = open(&f);
    let (user, trust) = config(&f);
    let set = repo.custom_commands(&user, &trust);
    repo.trust_repo_commands(&trust, &set.repo_digest).unwrap();

    let sel = Selection {
        commit: Some(head.clone()),
        ..Default::default()
    };
    let mut answers = HashMap::new();
    answers.insert("name".to_string(), "v1.0".to_string());
    let (_, argv) = repo
        .resolve_custom(&user, &trust, "repo", "tagit", &sel, &answers)
        .unwrap();
    assert_eq!(argv, ["git", "tag", "v1.0", head.as_str()]);
    let out = repo.run_custom(&user, &trust, "repo", "tagit", &sel, &answers).unwrap();
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(f.git(&["tag", "--list"]).trim(), "v1.0");

    // Missing selection, missing answer and an option-like answer are all refused before anything runs.
    let e = repo
        .resolve_custom(&user, &trust, "repo", "tagit", &Selection::default(), &answers)
        .unwrap_err()
        .to_string();
    assert!(e.contains("selected commit"), "{e}");
    assert!(repo
        .resolve_custom(&user, &trust, "repo", "tagit", &sel, &HashMap::new())
        .is_err());
    answers.insert("name".into(), "--delete".into());
    assert!(repo
        .resolve_custom(&user, &trust, "repo", "tagit", &sel, &answers)
        .unwrap_err()
        .to_string()
        .contains("option"));

    // A failing command reports its exit code instead of an error.
    answers.insert("name".into(), "v1.0".into()); // already exists now
    let out = repo.run_custom(&user, &trust, "repo", "tagit", &sel, &answers).unwrap();
    assert_ne!(out.code, 0);
    assert!(!out.stderr.is_empty());
}

#[test]
fn user_commands_load_without_trust_and_unknown_sources_are_refused() {
    let f = Fixture::new();
    f.commit_file("a.txt", "x\n", "init");
    let repo = open(&f);
    let (user, trust) = config(&f);
    std::fs::write(&user, r#"{"commands":[{"id":"u","title":"U","context":"global","run":["git","--version"]}, {"id":"","title":"bad","context":"global","run":["x"]}]}"#).unwrap();
    let set = repo.custom_commands(&user, &trust);
    assert_eq!(set.user.len(), 1);
    assert_eq!(
        set.errors.len(),
        1,
        "the invalid entry is reported, not silently dropped"
    );
    let out = repo
        .run_custom(&user, &trust, "user", "u", &Selection::default(), &HashMap::new())
        .unwrap();
    assert!(out.stdout.starts_with("git version"));
    assert!(repo
        .run_custom(&user, &trust, "elsewhere", "u", &Selection::default(), &HashMap::new())
        .is_err());
}

#[test]
fn menus_can_be_fed_by_a_command_and_outputs_have_modes() {
    let f = Fixture::new();
    f.commit_file("a.txt", "x\n", "init");
    f.git(&["branch", "feature-b"]);
    let repo = open(&f);
    let (user, trust) = config(&f);
    std::fs::write(
        &user,
        r#"{"commands":[
          {"id":"pick","title":"Pick branch","context":"global","output":"toast",
           "run":["git","rev-parse","--verify","{{target}}"],
           "prompts":[{"kind":"menu","name":"target","title":"Branch","from_command":["git","for-each-ref","--format=%(refname:short)","refs/heads"]}]},
          {"id":"quiet","title":"Quiet","context":"global","output":"silent","run":["git","--version"]},
          {"id":"plain","title":"Plain","context":"global","run":["git","--version"]},
          {"id":"bad1","title":"B1","context":"global","run":["x"],"prompts":[{"kind":"menu","name":"m","title":"m","options":["a"],"from_command":["git","status"]}]},
          {"id":"bad2","title":"B2","context":"global","run":["x"],"prompts":[{"kind":"menu","name":"m","title":"m","from_command":["git","{{later}}"]},{"kind":"input","name":"later","title":"l"}]},
          {"id":"bad3","title":"B3","context":"global","run":["x"],"prompts":[{"kind":"menu","name":"m","title":"m","from_command":["{{repo}}"]}]}
        ]}"#,
    )
    .unwrap();
    let set = repo.custom_commands(&user, &trust);
    assert_eq!(set.user.len(), 3);
    assert_eq!(set.errors.len(), 3, "{:?}", set.errors);
    assert_eq!(set.user[0].output, gt_core::CommandOutput::Toast);
    assert_eq!(set.user[1].output, gt_core::CommandOutput::Silent);
    assert_eq!(
        set.user[2].output,
        gt_core::CommandOutput::Dialog,
        "dialog is the default"
    );

    let none = Selection::default();
    let opts = repo
        .menu_options(&user, &trust, "user", "pick", "target", &none, &HashMap::new())
        .unwrap();
    assert!(
        opts.contains(&"main".to_string()) && opts.contains(&"feature-b".to_string()),
        "{opts:?}"
    );

    // Only command-fed menus of a real command can be asked for.
    assert!(repo
        .menu_options(&user, &trust, "user", "pick", "nope", &none, &HashMap::new())
        .is_err());
    assert!(repo
        .menu_options(&user, &trust, "user", "plain", "target", &none, &HashMap::new())
        .is_err());

    // Any chosen value is substituted like typed input (so an option-like one is still refused).
    let mut answers = HashMap::new();
    answers.insert("target".to_string(), "feature-b".to_string());
    let out = repo.run_custom(&user, &trust, "user", "pick", &none, &answers).unwrap();
    assert_eq!(out.code, 0, "{}", out.stderr);
    answers.insert("target".to_string(), "--all".to_string());
    assert!(repo
        .resolve_custom(&user, &trust, "user", "pick", &none, &answers)
        .is_err());
}

#[test]
fn policy_off_refuses_to_run_and_says_why() {
    let f = Fixture::new();
    f.commit_file(
        "a.txt", "x
", "init",
    );
    let repo = open(&f);
    let (user, trust) = config(&f);
    std::fs::write(
        &user,
        r#"{"commands":[{"id":"u","title":"U","context":"global","run":["git","--version"]}]}"#,
    )
    .unwrap();
    std::fs::write(user.with_file_name("policy.json"), r#"{"customCommands":"off"}"#).unwrap();
    assert!(repo.custom_commands(&user, &trust).disabled_by_policy);
    let e = repo
        .run_custom(&user, &trust, "user", "u", &Selection::default(), &HashMap::new())
        .unwrap_err()
        .to_string();
    assert!(e.contains("policy.json"), "{e}");
}

#[test]
fn a_menu_command_that_fails_or_prints_nothing_is_an_error() {
    let f = Fixture::new();
    f.commit_file("a.txt", "x\n", "init");
    let repo = open(&f);
    let (user, trust) = config(&f);
    std::fs::write(
        &user,
        r#"{"commands":[
          {"id":"fails","title":"F","context":"global","run":["git","status"],"prompts":[{"kind":"menu","name":"m","title":"m","from_command":["git","no-such-subcommand"]}]},
          {"id":"empty","title":"E","context":"global","run":["git","status"],"prompts":[{"kind":"menu","name":"m","title":"m","from_command":["git","tag","--list"]}]}
        ]}"#,
    )
    .unwrap();
    let none = Selection::default();
    assert!(repo
        .menu_options(&user, &trust, "user", "fails", "m", &none, &HashMap::new())
        .is_err());
    let e = repo
        .menu_options(&user, &trust, "user", "empty", "m", &none, &HashMap::new())
        .unwrap_err()
        .to_string();
    assert!(e.contains("no options"), "{e}");
}

#[test]
fn blob_diff_reports_sizes_and_previews_images_only() {
    let f = Fixture::new();
    // Not a real PNG: the preview just carries the bytes, the browser decides whether they render.
    f.commit_file("pic.png", "PNG-one", "add pic");
    f.commit_file("blob.bin", "\u{0}\u{1}\u{2}", "add bin");
    f.write("pic.png", "PNG-two-longer");
    let repo = open(&f);

    let d = repo.blob_diff(&DiffSpec::Unstaged { path: "pic.png".into() }).unwrap();
    assert_eq!((d.old_size, d.new_size), (Some(7), Some(14)));
    assert!(d.old.as_deref().unwrap().starts_with("data:image/png;base64,"));
    assert!(d.new.is_some() && !d.too_large);

    let c = repo
        .blob_diff(&DiffSpec::Commit {
            oid: "HEAD~1".into(),
            path: "pic.png".into(),
        })
        .unwrap();
    assert_eq!(c.old_size, None, "the first commit that adds a file has no old side");
    assert_eq!(c.new_size, Some(7));

    let b = repo
        .blob_diff(&DiffSpec::Commit {
            oid: "HEAD".into(),
            path: "blob.bin".into(),
        })
        .unwrap();
    assert_eq!(b.new_size, Some(3));
    assert!(b.new.is_none(), "non-images are never embedded");

    assert!(repo
        .blob_diff(&DiffSpec::Unstaged {
            path: "missing.png".into()
        })
        .is_err());
}

#[test]
fn editors_refuse_paths_outside_the_working_tree() {
    let f = Fixture::new();
    f.commit_file("a.txt", "x\n", "init");
    let repo = open(&f);
    for bad in ["../outside.txt", "-e", "nope.txt"] {
        assert!(repo.open_in_editor("vscode", bad, Some(1)).is_err(), "{bad}");
    }
    assert!(repo.open_in_editor("not-a-preset", "a.txt", None).is_err());
}

#[test]
fn pull_request_pages_must_belong_to_a_remote() {
    let f = Fixture::new();
    f.git(&["remote", "add", "origin", "git@github.com:me/r.git"]);
    f.git(&["remote", "add", "upstream", "https://github.com/o/r.git"]);
    let repo = open(&f);
    assert_eq!(repo.pr_remote("https://github.com/O/R/pull/9").unwrap(), "upstream");
    for bad in [
        "https://github.com/other/r/pull/9",
        "https://github.com/o/r/issues/9",
        "https://github.com/o/r/pull/9/../x",
        "file:///c:/x",
    ] {
        assert!(repo.pr_remote(bad).is_err(), "{bad}");
    }
}

#[test]
fn pull_request_branches_are_fetched_and_only_moved_forward() {
    let server = Fixture::new();
    server.commit_file("a.txt", "1", "one");
    server.git(&["switch", "-c", "feat/x"]);
    server.commit_file("a.txt", "2", "two");
    server.git(&["update-ref", "refs/pull/9/head", "HEAD"]);
    server.git(&["switch", "main"]);

    let local = Fixture::new();
    local.commit_file("seed", "s", "seed");
    let dir = server.path().to_string_lossy().into_owned();
    local.git(&["remote", "add", "origin", &dir]);
    let repo = open(&local);
    let ctl = OpControl::default();
    let tip = |r: &str| local.git(&["rev-parse", r]);
    let remote_tip = || server.git(&["rev-parse", "feat/x"]);

    let b = repo.prepare_branch("origin", 9, "feat/x", false, &ctl).unwrap();
    assert!(b.branch == "feat/x" && !b.stale && b.worktree.is_none());
    assert_eq!(tip("feat/x"), remote_tip());

    // New commits on the server move the local branch forward.
    server.git(&["switch", "feat/x"]);
    server.commit_file("a.txt", "3", "three");
    assert!(!repo.prepare_branch("origin", 9, "feat/x", false, &ctl).unwrap().stale);
    assert_eq!(tip("feat/x"), remote_tip());

    // Local commits are never thrown away.
    local.git(&["switch", "feat/x"]);
    local.commit_file("mine", "m", "mine");
    let mine = tip("feat/x");
    server.commit_file("a.txt", "4", "four");
    assert!(repo.prepare_branch("origin", 9, "feat/x", false, &ctl).unwrap().stale);
    assert_eq!(tip("feat/x"), mine);

    // A fork's request is read from the pull ref into its own branch.
    let fork = repo.prepare_branch("origin", 9, "main", true, &ctl).unwrap();
    assert_eq!(fork.branch, "pr/9");
    assert_eq!(tip("pr/9"), server.git(&["rev-parse", "refs/pull/9/head"]));

    assert!(repo.prepare_branch("origin", 9, "-x", false, &ctl).is_err());
}
