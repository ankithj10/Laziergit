//! Standalone `GIT_ASKPASS` helper. The desktop app embeds the same logic in its own executable;
//! this binary exists for tests and for packaging setups that prefer a separate helper.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(gt_git::askpass::run_helper(&args));
}
