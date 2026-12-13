//! Submodules against real git. Local-path submodule clones need `protocol.file.allow=always`.

use gt_git::runner::CommandLog;
use gt_git::{Git, Repo};
use gt_testkit::Fixture;

fn open(f: &Fixture) -> Repo {
    let git = Git::new(None, CommandLog::default()).expect("git available");
    Repo::open(git, f.path()).expect("open repo")
}

fn oid(f: &Fixture, rev: &str) -> String {
    f.git(&["rev-parse", rev]).trim().to_string()
}

fn with_submodule() -> (Fixture, Fixture, Repo) {
    // Local-path clones are blocked by default; applies to every git this test process spawns.
    std::env::set_var("GIT_CONFIG_COUNT", "1");
    std::env::set_var("GIT_CONFIG_KEY_0", "protocol.file.allow");
    std::env::set_var("GIT_CONFIG_VALUE_0", "always");
    let lib = Fixture::new();
    lib.commit_file("lib.txt", "v1\n", "lib v1");
    let sup = Fixture::new();
    sup.commit_file("main.txt", "m\n", "main");
    sup.git(&["config", "protocol.file.allow", "always"]);
    sup.git(&[
        "submodule",
        "add",
        "-q",
        &lib.path().display().to_string(),
        "vendor/lib",
    ]);
    sup.git(&["commit", "-qm", "add lib"]);
    let repo = open(&sup);
    (lib, sup, repo)
}

#[test]
fn list_reports_state_and_dirty() {
    let (lib, sup, repo) = with_submodule();
    let list = repo.submodules().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(
        (list[0].path.as_str(), list[0].state.as_str(), list[0].dirty),
        ("vendor/lib", "clean", false)
    );
    assert_eq!(list[0].oid, oid(&lib, "HEAD"));
    // Uncommitted work inside it.
    sup.write("vendor/lib/lib.txt", "edited\n");
    assert!(repo.submodules().unwrap()[0].dirty);
    sup.git(&["-C", "vendor/lib", "checkout", "--", "lib.txt"]);
    // A new commit inside it that the superproject does not record yet.
    sup.write("vendor/lib/n.txt", "n\n");
    sup.git(&["-C", "vendor/lib", "add", "n.txt"]);
    sup.git(&[
        "-C",
        "vendor/lib",
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@e",
        "commit",
        "-qm",
        "inner",
    ]);
    assert_eq!(repo.submodules().unwrap()[0].state, "moved");
}

#[test]
fn update_inits_and_follows_the_remote_branch() {
    let (lib, sup, repo) = with_submodule();
    sup.git(&["submodule", "deinit", "-f", "vendor/lib"]);
    assert_eq!(repo.submodules().unwrap()[0].state, "uninitialized");
    repo.update_submodules(None, false).unwrap();
    assert_eq!(repo.submodules().unwrap()[0].state, "clean");
    // The library moves on; --remote brings its branch tip in.
    lib.commit_file("lib.txt", "v2\n", "lib v2");
    repo.update_submodules(Some("vendor/lib"), true).unwrap();
    let sm = &repo.submodules().unwrap()[0];
    assert_eq!(sm.state, "moved");
    assert_eq!(sm.oid, sup.git(&["-C", "vendor/lib", "rev-parse", "HEAD"]).trim());
    assert_eq!(sm.oid, oid(&lib, "HEAD"));
    assert!(repo.update_submodules(Some("--evil"), false).is_err());
}

#[test]
fn add_and_remove() {
    let (_lib, sup, repo) = with_submodule();
    let other = Fixture::new();
    other.commit_file("o.txt", "o\n", "other");
    repo.add_submodule(&other.path().display().to_string(), "vendor/other", None)
        .unwrap();
    assert_eq!(repo.submodules().unwrap().len(), 2);
    assert!(repo
        .add_submodule("ext::sh -c touch /tmp/x", "vendor/bad", None)
        .is_err());
    repo.remove_submodule("vendor/other").unwrap();
    assert_eq!(repo.submodules().unwrap().len(), 1);
    assert!(!sup.path().join("vendor/other").exists());
    assert!(!sup.path().join(".git/modules/vendor/other").exists());
    assert!(repo.remove_submodule("main.txt").is_err());
    // Removing the last one leaves an empty .gitmodules, which must read as "none", not an error.
    repo.remove_submodule("vendor/lib").unwrap();
    assert!(repo.submodules().unwrap().is_empty());
}
