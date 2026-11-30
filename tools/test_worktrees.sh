#!/usr/bin/env bash
# Throwaway native Git repository, bare origin, and fake home only.
set -euo pipefail
unset CDPATH
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
export HOME="$tmp/home" GIT_CONFIG_NOSYSTEM=1
unset CARGO_TARGET_DIR GIT_DIR GIT_WORK_TREE
mkdir -p "$HOME" "$tmp/main/tools"
mkdir "$tmp/bin"
real_git=$(command -v git)
export real_git
cat > "$tmp/bin/git" <<'EOF'
#!/usr/bin/env bash
if [[ " $* " = *' worktree prune '* ]]; then echo 'unexpected global prune' >&2; exit 99; fi
if [[ " $* " = *' worktree remove '* ]]; then
    for arg in "$@"; do [ "$arg" != --force ] || { echo 'unexpected force' >&2; exit 99; }; done
    if [[ ${*: -1} = */refused ]]; then exit 1; fi
    if [[ ${*: -1} = */admin-left* ]]; then
        # Model Git deleting the checkout but failing to remove its admin dir.
        find "${*: -1}" -mindepth 1 -delete
        if [[ ${*: -1} = */admin-left-gone ]]; then rmdir "${*: -1}"; fi
        exit 1
    fi
    if [[ ${*: -1} = */partial ]]; then
        "$real_git" "$@"
        mkdir -p "${*: -1}"
        echo held > "${*: -1}/held"
        exit 1
    fi
fi
if [[ " $* " = *' fetch '* ]]; then printf '%s\n' "$*" >> "$HOME/fetches"; fi
if [[ " $* " = *' status '* && " $* " != *' --untracked-files=all '* ]]; then exit 99; fi
exec "$real_git" "$@"
EOF
chmod +x "$tmp/bin/git"
export PATH="$tmp/bin:$PATH"
git init -q --bare "$tmp/origin"
git init -q "$tmp/main"
cd "$tmp/main"
git config user.email test@example.invalid
git config user.name Test
cp "$here/worktrees.sh" "$here/git.sh" "$here/target-dir.sh" tools/
printf 'target-demo/\n' > .gitignore
git add .
git commit -qm initial
git remote add origin "$tmp/origin"
git push -q -u origin HEAD
for name in current locked dirty untracked unpublished 'clean space' recent old ignored; do
    git worktree add -q -b "${name// /-}" "$tmp/$name"
done
git worktree lock "$tmp/locked"
echo dirty >> "$tmp/dirty/.gitignore"
echo untracked > "$tmp/untracked/file"
git -C "$tmp/unpublished" commit -qm unpublished --allow-empty
mkdir -p "$tmp/ignored/target-demo"
echo ignored > "$tmp/ignored/target-demo/render"
run() { bash "$tmp/current/tools/worktrees.sh" "$@"; }
run > "$tmp/list"
for reason in 'main checkout' 'current checkout' locked 'uncommitted changes' 'commits not on origin'; do
    grep -q "kept: $reason" "$tmp/list"
done
grep -Fq 'clean space: removable (clean, pushed, unlocked)' "$tmp/list"
grep -q 'fetch --prune origin' "$HOME/fetches"
grep -Fq 'untracked: kept: uncommitted changes' "$tmp/list"
# An exported CDPATH must not send the script's cd into another folder.
mkdir -p "$tmp/decoy/tools"
(cd "$tmp/current" && CDPATH="$tmp/decoy" bash tools/worktrees.sh --no-fetch) > "$tmp/cdpath"
grep -Fq 'current: kept: current checkout' "$tmp/cdpath"
if grep -Fq "$tmp/decoy" "$tmp/cdpath"; then exit 1; fi
# Squash merges delete the branch, but GitHub retains the original PR head.
git worktree add -q -b squash "$tmp/squash"
git -C "$tmp/squash" commit -qm pr --allow-empty
git -C "$tmp/squash" push -q origin HEAD:refs/heads/pr
git --git-dir="$tmp/origin" update-ref refs/pull/7/head "$(git -C "$tmp/squash" rev-parse HEAD)"
git -C "$tmp/squash" push -q origin --delete pr
git worktree add -q --detach "$tmp/reviewer" squash
git worktree add -q -b extra "$tmp/extra" squash
git -C "$tmp/extra" commit -qm local --allow-empty
run --no-fetch > "$tmp/before-pr-fetch"
grep -Fq 'squash: kept: commits not on origin' "$tmp/before-pr-fetch"
fetches=$(wc -l < "$HOME/fetches")
run > "$tmp/pr-fetch"
[ "$(wc -l < "$HOME/fetches")" = "$((fetches + 1))" ]
for n in squash reviewer; do grep -Fq "$n: removable" "$tmp/pr-fetch"; done
grep -Fq 'extra: kept: commits not on origin' "$tmp/pr-fetch"
git show-ref --verify refs/rztray/pull/7 >/dev/null
run --no-fetch > "$tmp/cached-pr"
grep -Fq 'squash: removable' "$tmp/cached-pr"
[ "$(wc -l < "$HOME/fetches")" = "$((fetches + 1))" ]
# A force-pushed PR head must replace the private ref, protecting the old head.
git worktree add -q -b replacement "$tmp/replacement" HEAD
git -C "$tmp/replacement" commit -qm replacement --allow-empty
new_head=$(git -C "$tmp/replacement" rev-parse HEAD)
git -C "$tmp/replacement" push -q --force origin HEAD:refs/pull/7/head
run > "$tmp/force-pushed"
[ "$(git rev-parse refs/rztray/pull/7)" = "$new_head" ]
grep -Fq 'squash: kept: commits not on origin' "$tmp/force-pushed"
# Another remote cannot authorize deletion of commits missing from origin.
git init -q --bare "$tmp/second"
git remote add second "$tmp/second"
git -C "$tmp/unpublished" push -q second HEAD:refs/heads/published
run --no-fetch > "$tmp/second-remote"
grep -Fq 'unpublished: kept: commits not on origin' "$tmp/second-remote"
# Fetch failure must abort before even a known-removable worktree is touched.
git remote set-url origin "$tmp/unreachable"
if run --remove 'clean space' > "$tmp/fetch-failed" 2>&1; then exit 1; fi
[ -f "$tmp/clean space/.git" ]
if grep -q ': removed' "$tmp/fetch-failed"; then exit 1; fi
git remote set-url origin "$tmp/origin"
# --prune must drop a stale branch ref before deciding reachability.
git update-ref refs/remotes/origin/stale "$(git -C "$tmp/extra" rev-parse HEAD)"
run > "$tmp/pruned"
grep -Fq 'extra: kept: commits not on origin' "$tmp/pruned"
if git show-ref --verify refs/remotes/origin/stale; then exit 1; fi
for n in refused partial admin-left admin-left-gone; do git worktree add -q -b "$n" "$tmp/$n"; done
run --no-fetch --remove admin-left admin-left-gone > "$tmp/admin-left-output"
for n in admin-left admin-left-gone; do
    grep -Fq "$n: removed (its admin entry is left: in use by another process; \"git worktree prune\" clears it later)" "$tmp/admin-left-output"
    [ ! -e "$tmp/$n/.git" ]
done
rmdir "$tmp/admin-left"
if run --no-fetch --remove refused partial > "$tmp/remove-failed"; then exit 1; fi
grep -Fq 'refused: kept: git worktree remove refused' "$tmp/remove-failed"
grep -Fq "partial: partly removed: unregistered leftover holding the files git did not delete; delete this folder by hand once nothing uses it: $tmp/partial" "$tmp/remove-failed"
[ -f "$tmp/partial/held" ]
rc=0
run --no-fetch --remove locked dirty untracked unpublished current main missing > "$tmp/refused-output" || rc=$?
[ "$rc" != 0 ]
grep -Fq 'untracked: kept: uncommitted changes' "$tmp/refused-output"
run --no-fetch --remove 'clean space' --dry-run > "$tmp/dry"
grep -q 'would remove' "$tmp/dry"; [ -d "$tmp/clean space" ]
run --no-fetch --remove 'clean space' ignored > "$tmp/removed"
[ ! -e "$tmp/clean space" ]
[ ! -e "$tmp/ignored" ]
# Age all admin entries and root; status must not refresh index mtimes.
admin=$(git -C "$tmp/old" rev-parse --absolute-git-dir)
find "$admin" -exec touch -d '2 days ago' {} +
find "$tmp/old" -maxdepth 1 -exec touch -d '2 days ago' {} +
run --no-fetch --remove --finished > "$tmp/bulk"
[ ! -e "$tmp/old" ]
[ -d "$tmp/recent" ]
grep -q 'recent: kept: touched within 24 hours' "$tmp/bulk"
# A recent nested admin log protects an otherwise old worktree.
git worktree add -q -b logged "$tmp/logged"
admin=$(git -C "$tmp/logged" rev-parse --absolute-git-dir)
mkdir -p "$admin/logs/nested"
touch "$admin/logs/nested/recent"
find "$admin" "$tmp/logged" -exec touch -d '2 days ago' {} +
touch "$admin/logs/nested/recent"
run --no-fetch --remove --finished > "$tmp/log-age"
grep -Fq 'logged: kept: touched within 24 hours' "$tmp/log-age"
# A cache whose owner was removed is swept by the maintenance command.
mkdir -p "$HOME/.cache/rztray-target-dead0001"
echo "$tmp/clean space" > "$HOME/.cache/rztray-target-dead0001/.rztray-checkout"
run --no-fetch --remove recent > "$tmp/final"
[ ! -e "$HOME/.cache/rztray-target-dead0001" ]
# Check the exact status mode, since normal porcelain also spots directories.
PATH="$tmp/bin:$PATH" run --no-fetch > "$tmp/all-untracked"
if grep -q 'cannot read status' "$tmp/all-untracked"; then exit 1; fi
git worktree add -q -b duplicate-a "$tmp/a/same"
git worktree add -q -b duplicate-b "$tmp/b/same"
if run --no-fetch --remove same > "$tmp/ambiguous"; then exit 1; fi
grep -q 'ambiguous' "$tmp/ambiguous"
[ -d "$tmp/a/same" ]; [ -d "$tmp/b/same" ]

# Windows Git integration lives on drvfs; Linux-only runners skip it.
if command -v git.exe >/dev/null && command -v wslpath >/dev/null && [[ $(wslpath -w "$here") =~ ^[A-Za-z]: ]]; then
    mkdir -p "$here/../target-demo"
    win_tmp=$(mktemp -d "$here/../target-demo/worktree-test.XXXXXXXX")
    holder=''
    cleanup_win() {
        if [ -n "$holder" ]; then
            touch "$win_tmp/stop"
            wait "$holder" || :
        fi
        rm -rf -- "$win_tmp"
    }
    trap 'cleanup_win; rm -rf -- "$tmp"' EXIT
    wg() { local p=$1; shift; git.exe -C "$(wslpath -w "$p")" "$@"; }
    git.exe init -q "$(wslpath -w "$win_tmp/main")"
    wg "$win_tmp/main" config core.autocrlf false
    wg "$win_tmp/main" config user.email test@example.invalid
    wg "$win_tmp/main" config user.name Test
    mkdir "$win_tmp/main/tools"
    echo tracked > "$win_tmp/main/held-file"
    cp "$here/worktrees.sh" "$here/git.sh" "$here/target-dir.sh" "$win_tmp/main/tools/"
    wg "$win_tmp/main" add .
    wg "$win_tmp/main" commit -qm initial
    git.exe init -q --bare "$(wslpath -w "$win_tmp/origin")"
    wg "$win_tmp/main" remote add origin "$(wslpath -w "$win_tmp/origin")"
    wg "$win_tmp/main" push -q -u origin HEAD
    for n in current victim held; do wg "$win_tmp/main" worktree add -q -b "$n" "$(wslpath -w "$win_tmp/$n")"; done
    wg "$win_tmp/victim" commit -qm pr --allow-empty
    wg "$win_tmp/victim" push -q origin HEAD:refs/pull/7/head
    bash "$win_tmp/current/tools/worktrees.sh" > "$tmp/win-pr"
    grep -Fq 'victim: removable' "$tmp/win-pr"
    wg "$win_tmp/main" show-ref --verify refs/rztray/pull/7 > /dev/null
    # Native Git opens main but cannot interpret these Windows admin pointers.
    bash "$win_tmp/main/tools/worktrees.sh" --no-fetch --remove victim > "$tmp/win-main" || { cat "$tmp/win-main"; exit 1; }
    [ ! -e "$win_tmp/victim" ]
    [ -f "$win_tmp/main/.git/worktrees/current/HEAD" ]
    [ -f "$win_tmp/main/.git/worktrees/held/HEAD" ]
    bash "$win_tmp/current/tools/worktrees.sh" --no-fetch > "$tmp/win-current"
    grep -q 'current: kept: current checkout' "$tmp/win-current"
    alternate=${win_tmp/Users/users}
    if [ "$alternate" != "$win_tmp" ] && [ "$alternate" -ef "$win_tmp" ]; then
        if bash "$alternate/current/tools/worktrees.sh" --no-fetch --remove "$alternate/current" > "$tmp/case"; then exit 1; fi
        grep -q 'current: kept: current checkout' "$tmp/case"
        if grep -q 'unknown or ambiguous' "$tmp/case"; then exit 1; fi
    else echo 'skip case alias: no case-insensitive alternate path'; fi
    # pwsh_run hands the folder over as data: pasted between quotes, a ' in
    # the checkout's path would end the string and run the rest as PowerShell.
    . "$here/install.sh"
    # Set-Location alone need not change the Win32 cwd; hold the actual cwd.
    pwsh_run dir "$(wslpath -w "$win_tmp")" <<'EOF' & holder=$!
Set-Location -LiteralPath ($dir + '\held')
[Environment]::CurrentDirectory = $dir + '\held'
Set-Content -LiteralPath ($dir + '\ready') -Value ready
while (!(Test-Path -LiteralPath ($dir + '\stop'))) { Start-Sleep -Milliseconds 100 }
EOF
    for n in {1..100}; do [ ! -f "$win_tmp/ready" ] || break; sleep .1; done
    [ -f "$win_tmp/ready" ]
    mkdir -p "$HOME/.cache/rztray-target-dead0002"
    echo "$win_tmp/held" > "$HOME/.cache/rztray-target-dead0002/.rztray-checkout"
    bash "$win_tmp/current/tools/worktrees.sh" --no-fetch --remove held > "$tmp/held"
    grep -q 'removed (empty folder left: in use by another process' "$tmp/held"
    [ -d "$win_tmp/held" ]
    [ -z "$(find "$win_tmp/held" -mindepth 1 -print -quit)" ]
    [ ! -e "$win_tmp/main/.git/worktrees/held" ]
    [ ! -e "$HOME/.cache/rztray-target-dead0002" ]
    wg "$win_tmp/main" worktree list --porcelain > "$tmp/after-held"
    if grep -q '/held' "$tmp/after-held"; then exit 1; fi
    [ -f "$win_tmp/main/.git/worktrees/current/HEAD" ]
    touch "$win_tmp/stop"
    wait "$holder"
    holder=''
    rm -f "$win_tmp/stop" "$win_tmp/ready"
    wg "$win_tmp/main" worktree add -q -b blocked "$(wslpath -w "$win_tmp/blocked")"
    pwsh_run dir "$(wslpath -w "$win_tmp")" <<'EOF' & holder=$!
$stream = [IO.File]::Open($dir + '\blocked\held-file', 'Open', 'Read', 'Read')
Set-Content -LiteralPath ($dir + '\ready') -Value ready
try { while (!(Test-Path -LiteralPath ($dir + '\stop'))) { Start-Sleep -Milliseconds 100 } } finally { $stream.Dispose() }
EOF
    for n in {1..100}; do [ ! -f "$win_tmp/ready" ] || break; sleep .1; done
    [ -f "$win_tmp/ready" ]
    if bash "$win_tmp/current/tools/worktrees.sh" --no-fetch --remove blocked > "$tmp/blocked"; then exit 1; fi
    grep -q 'partly removed: unregistered leftover holding the files git did not delete' "$tmp/blocked"
    [ -f "$win_tmp/blocked/held-file" ]
    cleanup_win
    holder=''
    trap 'rm -rf -- "$tmp"' EXIT
else echo 'skip Windows Git integration and case alias: requires git.exe/wslpath and a checkout on a Windows drive (drvfs)'; fi
echo 'ok   worktree lifecycle'
