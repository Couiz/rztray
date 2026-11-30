#!/usr/bin/env bash
# Local CI, from the checkout root: wsl -- bash tools/ci.sh [options]
set -euo pipefail
# An exported CDPATH would send the relative cd elsewhere, and make it print.
unset CDPATH
cd "$(dirname "$0")/.."
. tools/git.sh
die() { echo "ci: $*" >&2; exit 2; }
help() {
    echo 'Usage: tools/ci.sh [--fail-fast] [--only STEP,...] [--skip STEP,...]'
    echo '                   [--win-tests] [--status | --status-dry-run] [--list]'
    echo 'Default: all checks, continuing after failures. Logs stay in target-demo/.'
    echo 'Partial runs cannot publish a status. Install deny: cargo install --locked cargo-deny'
}
only='' skip='' partial=0 fast=0 win=0 status=0 dry=0 list=0
while [ $# -gt 0 ]; do
    case $1 in
        --only | --skip)
            if [ $# -lt 2 ] || [ -z "$2" ]; then die "$1 needs step names"; fi
            if [ "$1" = --only ]; then only=${only:+$only,}$2; else skip=${skip:+$skip,}$2; fi
            partial=1; shift ;;
        --fail-fast) fast=1 ;;
        --win-tests) win=1 ;;
        --status) status=1 ;;
        --status-dry-run) status=1; dry=1 ;;
        --list) list=1 ;;
        -h | --help) help; exit 0 ;;
        *) die "unknown option: $1" ;;
    esac
    shift
done
steps=(fmt clippy clippy-win test)
for script in tools/test_*.sh; do
    [ -f "$script" ] || continue
    name=${script##*/}; steps+=("${name%.sh}")
done
steps+=(build demo-clippy demo-clippy-win demo-test demo-build deny)
if [ "$win" = 1 ]; then steps+=(win-tests); fi
if [ "$list" = 1 ]; then printf '%s\n' "${steps[@]}"; exit 0; fi
for selection in "$only" "$skip"; do
    [ -n "$selection" ] || continue
    [[ $selection != ,* && $selection != *, && $selection != *,,* ]] || die 'empty step name'
    IFS=, read -ra names <<< "$selection"
    for name in "${names[@]}"; do
        found=0
        for step in "${steps[@]}"; do [ "$name" != "$step" ] || found=1; done
        [ "$found" = 1 ] || die "unknown step: $name (see --list)"
    done
done
git_here() { rz_git "$PWD" "$@" | tr -d '\r'; }
status_preflight() {
    local changes head
    [ "$partial" = 0 ] || die 'status requires a complete run (no --only/--skip)'
    changes=$(git_here status --porcelain --untracked-files=all) || die 'cannot inspect working tree'
    [ -z "$changes" ] || die 'status requires a clean tree, including untracked files'
    # The commit is fixed by the first call, before the checks: the call after
    # them must find the same one, never adopt a new HEAD.
    head=$(git_here rev-parse --verify HEAD)
    [ -z "${sha:-}" ] || [ "$head" = "$sha" ] || die 'HEAD changed during checks'
    sha=$head
    origin=$(git_here remote get-url origin)
    case $origin in
        https://github.com/*) repo=${origin#https://github.com/} ;;
        git@github.com:*) repo=${origin#git@github.com:} ;;
        ssh://git@github.com/*) repo=${origin#ssh://git@github.com/} ;;
        *) die 'origin must be a GitHub repository URL' ;;
    esac
    repo=${repo%.git}
    [[ $repo =~ ^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$ ]] || die 'invalid origin repository'
    # Query the remote commit object, rather than trusting stale tracking refs.
    remote_sha=$(gh api "repos/$repo/commits/$sha" --jq .sha) || die 'HEAD is not accessible on origin'
    [ "$remote_sha" = "$sha" ] || die 'remote did not resolve HEAD'
}
if [ "$status" = 1 ]; then status_preflight; fi
. tools/target-dir.sh
rz_target_prepare
base_target=$CARGO_TARGET_DIR
mkdir -p target-demo
# Leave room for this run; consider only real directories with mktemp names.
while IFS= read -r -d '' old_log; do
    rm -rf -- "$old_log"
done < <(find "$PWD/target-demo" -mindepth 1 -maxdepth 1 -type d \
    -regextype posix-extended -regex '.*/ci\.[A-Za-z0-9]{8}' -printf '%T@ %p\0' |
    sort -zrn | tail -z -n +5 | cut -z -d ' ' -f2-)
logs=$(mktemp -d "$PWD/target-demo/ci.XXXXXXXX")
echo "Logs: $logs"
echo "Target dir: $base_target (demo: $base_target-demo)"
win_tests() {
    local artifacts="$logs/windows-artifacts.json" folder exe copy failed=0
    local -a executables
    cargo test --workspace --target x86_64-pc-windows-gnu --no-run --message-format=json > "$artifacts" || return
    # Cargo JSON identifies this build's test harnesses, excluding stale exes.
    folder=$(mktemp -d "$PWD/target-demo/windows-tests.XXXXXXXX")
    python3 -c 'import json,sys; [print(x["executable"]) for x in map(json.loads,sys.stdin) if x.get("reason")=="compiler-artifact" and x.get("profile",{}).get("test") and x.get("executable")]' < "$artifacts" > "$logs/windows-executables.txt"
    mapfile -t executables < "$logs/windows-executables.txt"
    [ "${#executables[@]}" -gt 0 ] || { echo 'No Windows test harnesses produced' >&2; return 1; }
    for exe in "${executables[@]}"; do
        copy="$folder/${exe##*/}"
        cp "$exe" "$copy"
        echo "Windows tests: ${exe##*/}"
        "$copy" < /dev/null || failed=1
    done
    rm -rf "$folder"
    return "$failed"
}
run_step() {
    local name=$1
    export CARGO_TARGET_DIR=$base_target
    case $name in demo-*) export CARGO_TARGET_DIR="$base_target-demo" ;; esac
    case $name in
        fmt) cargo fmt --all --check ;;
        clippy) cargo clippy --workspace --all-targets -- -D warnings ;;
        clippy-win) cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu -- -D warnings ;;
        test) cargo test --workspace ;;
        test_*)
            if [ "$name" = test_install ]; then export RZ_TEST_POWERSHELL=require; fi
            bash "tools/$name.sh" ;;
        build) cargo win ;;
        demo-clippy) cargo clippy --workspace --all-targets --features rztray/demo -- -D warnings ;;
        demo-clippy-win) cargo clippy --workspace --all-targets --features rztray/demo --target x86_64-pc-windows-gnu -- -D warnings ;;
        demo-test) cargo test --workspace --features rztray/demo ;;
        demo-build) cargo win -p rztray --features rztray/demo ;;
        deny)
            command -v cargo-deny >/dev/null || { echo 'Missing cargo-deny: run cargo install --locked cargo-deny in WSL' >&2; return 1; }
            cargo deny --all-features check ;;
        win-tests) win_tests ;;
    esac
}
results=() times=() failed=0 passed=0 stopped=0
start=$SECONDS
for step in "${steps[@]}"; do
    if [ "$stopped" = 1 ] || { [ -n "$only" ] && [[ ,$only, != *",$step,"* ]]; } || [[ ,$skip, == *",$step,"* ]]; then
        results+=(skipped); times+=(0); continue
    fi
    echo "=== $step ==="
    began=$SECONDS
    # Keep errexit inside the step: invoking a function as an if condition disables it.
    set +e
    (set -e; run_step "$step") 2>&1 | tee "$logs/$step.log"
    rc=${PIPESTATUS[0]}
    set -e
    times+=("$((SECONDS - began))")
    if [ "$rc" = 0 ]; then
        results+=(ok); passed=$((passed + 1))
    else
        results+=(FAIL); failed=1
        [ "$fast" = 0 ] || stopped=1
    fi
done
elapsed=$((SECONDS - start))
printf '\n%-24s %-8s %s\n' STEP RESULT SECONDS
for i in "${!steps[@]}"; do
    printf '%-24s %-8s %s\n' "${steps[i]}" "${results[i]}" "${times[i]}"
    if [ "${results[i]}" = FAIL ]; then echo "  log: $logs/${steps[i]}.log"; fi
done
echo "Total: ${elapsed}s; $passed/${#steps[@]} steps passed; partial=$partial"
if [ "$status" = 1 ]; then
    # Refuse attribution if the checkout changed during the checks.
    status_preflight
    state=success
    [ "$failed" = 0 ] || state=failure
    # The description is public: keep the machine's name out of it.
    description="$passed/${#steps[@]} steps passed in $((elapsed / 60))m$((elapsed % 60))s"
    description=${description:0:140}
    request=(gh api --method POST "repos/$repo/statuses/$sha" -f context=ci/local -f "state=$state" -f "description=$description")
    if [ "$dry" = 1 ]; then printf '%q ' "${request[@]}"; echo; else "${request[@]}"; fi
fi
exit "$failed"
