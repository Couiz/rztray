//! Records the git commit rzctl is built from, for `rzctl dump`:
//! `RZCTL_COMMIT` if set, else GitHub Actions' `GITHUB_SHA`, else `git
//! rev-parse`, else "unknown". For Windows targets, also compiles the icon
//! and version resources (res/winres.rs, shared with rztray).

use std::process::Command;

include!("../../res/winres.rs");

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (!s.is_empty()).then_some(s)
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    compile(
        "rzctl.exe",
        "Command-line control for Razer mice and keyboards, without Synapse",
        None,
        &[],
    );
    println!("cargo:rerun-if-env-changed=RZCTL_COMMIT");
    println!("cargo:rerun-if-env-changed=GITHUB_SHA");
    let short = |s: String| s.chars().take(12).collect::<String>();
    let commit = std::env::var("RZCTL_COMMIT")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("GITHUB_SHA").ok().map(short))
        .or_else(|| git(&["rev-parse", "--short=12", "HEAD"]))
        .unwrap_or_else(|| "unknown".into());
    println!("cargo:rustc-env=RZCTL_COMMIT={commit}");
    // Rebuild when HEAD moves: HEAD itself, the branch it points at, and
    // packed refs.
    let mut watch = vec![git(&["rev-parse", "--git-path", "HEAD"])];
    if let Some(r) = git(&["symbolic-ref", "-q", "HEAD"]) {
        watch.push(git(&["rev-parse", "--git-path", &r]));
    }
    watch.push(git(&["rev-parse", "--git-path", "packed-refs"]));
    for p in watch.into_iter().flatten() {
        println!("cargo:rerun-if-changed={p}");
    }
}
