#!/usr/bin/env bash
# List or remove finished worktrees using the checkout's native Git.
set -euo pipefail
# An exported CDPATH would send the relative cd elsewhere, and make it print.
unset CDPATH
cd "$(dirname "$0")/.."
. tools/git.sh
root=$(pwd -P)
windows_git=0
if ! git -C "$root" rev-parse --git-dir >/dev/null 2>&1; then windows_git=1; fi
fetch=1 remove=0 finished=0 dry=0 hours=24
names=()
die() { echo "worktrees: $*" >&2; exit 2; }
while [ $# -gt 0 ]; do
    case $1 in
        --no-fetch) fetch=0 ;;
        --remove) remove=1 ;;
        --finished) finished=1 ;;
        --dry-run) dry=1 ;;
        --min-age-hours)
            shift; [ $# -gt 0 ] || die 'missing age'
            hours=$1; [[ $hours =~ ^[0-9]+$ && ${#hours} -le 6 ]] || die 'invalid age' ;;
        -h|--help)
            echo 'Usage: tools/worktrees.sh [--no-fetch] [--remove NAME... | --remove --finished [--min-age-hours N]] [--dry-run]'; exit 0 ;;
        --*) die "unknown option: $1" ;;
        *) names+=("$1") ;;
    esac
    shift
done
[ "$remove" = 1 ] || { [ "$finished" = 0 ] && [ "$dry" = 0 ] && [ "${#names[@]}" = 0 ]; } || die 'names/finished/dry-run require --remove'
if [ "$remove" = 1 ]; then
    [ "$finished" = 1 ] || [ "${#names[@]}" -gt 0 ] || die '--remove needs names or --finished'
fi
[ "$finished" = 0 ] || [ "${#names[@]}" = 0 ] || die '--finished cannot be combined with names'
repo_git() {
    local repo=$1; shift
    if [ "$windows_git" = 1 ]; then git.exe -C "$(wslpath -w "$repo")" "$@"
    else git -C "$repo" "$@"; fi
}
git_here() { repo_git "$root" "$@"; }
native_path() {
    local p=${1%$'\r'}
    if [[ $p =~ ^[A-Za-z]:[/\\] ]]; then
        if command -v wslpath >/dev/null; then wslpath -u "$p"; return; fi
        if command -v cygpath >/dev/null; then cygpath -u "$p"; return; fi
    fi
    printf '%s\n' "$p"
}
if [ "$windows_git" = 1 ]; then
    command -v git.exe >/dev/null && command -v wslpath >/dev/null ||
        die 'Windows checkout requires git.exe and wslpath; refusing maintenance'
fi
listing=$(git_here worktree list --porcelain)
# Native Git can open a Windows clone's main .git directory, but cannot
# interpret its Windows gitdir pointers. Select the creator before mutations.
if [ "$windows_git" = 0 ] && grep -Eq '^worktree .*([A-Za-z]:[/\\])' <<< "$listing"; then
    command -v git.exe >/dev/null && command -v wslpath >/dev/null ||
        die 'Windows worktree paths require git.exe and wslpath; refusing maintenance'
    windows_git=1
    listing=$(git_here worktree list --porcelain)
fi
if [ "$fetch" = 1 ]; then
    # Fetch origin branches as well as PR heads in one fetch.
    # A wildcard matching no refs is valid (plain bare origins have no PRs).
    git_here fetch --prune origin '+refs/heads/*:refs/remotes/origin/*' '+refs/pull/*/head:refs/rztray/pull/*'
fi
paths=() locks=()
while IFS= read -r line; do
    line=${line%$'\r'}
    case $line in
        'worktree '*) paths+=("$(native_path "${line#worktree }")"); locks+=(0) ;;
        locked*) locks[${#locks[@]}-1]=1 ;;
    esac
done <<< "$listing"
now=$(date +%s)
verdict() {
    local p=$1 i=$2 changes count admin newest
    reason=''
    if [ "$p" -ef "${paths[0]}" ]; then reason='main checkout'
    elif [ "$p" -ef "$root" ]; then reason='current checkout'
    elif [ "${locks[i]}" = 1 ]; then reason='locked'
    elif [ ! -d "$p" ]; then reason='missing checkout'
    elif ! changes=$(repo_git "$p" --no-optional-locks status --porcelain --untracked-files=all); then reason='cannot read status'
    elif [ -n "$changes" ]; then reason='uncommitted changes (including untracked files)'
    elif ! count=$(repo_git "$p" rev-list --count HEAD --not --remotes=origin --glob='refs/rztray/pull/*'); then reason='cannot inspect commits'
    elif [ "${count%$'\r'}" != 0 ]; then reason='commits not on origin (no branch or pull request has them)'
    elif [ "$finished" = 1 ]; then
        admin=$(repo_git "$p" rev-parse --absolute-git-dir) || { reason='cannot read admin dir'; return; }
        admin=$(native_path "$admin")
        newest=$(find "$admin" "$p" -maxdepth 1 -printf '%T@\n' | sort -nr | head -1)
        if [ -d "$admin/logs" ]; then
            newest=$( { printf '%s\n' "$newest"; find "$admin/logs" -printf '%T@\n'; } | sort -nr | head -1)
        fi
        if ((now - ${newest%%.*} < 10#$hours * 3600)); then reason="touched within $hours hours"; fi
    fi
}
selected=(); failed=0
for name in "${names[@]}"; do
    matches=()
    for i in "${!paths[@]}"; do
        p=${paths[i]}
        if [ "$name" = "${p##*/}" ] || [ "$(native_path "$name")" -ef "$p" ]; then matches+=("$i"); fi
    done
    if [ "${#matches[@]}" != 1 ]; then echo "$name: kept: unknown or ambiguous worktree"; failed=1
    else selected+=("${matches[0]}"); fi
done
for i in "${!paths[@]}"; do
    p=${paths[i]}
    verdict "$p" "$i"
    chosen=0
    if [ "$finished" = 1 ]; then chosen=1; fi
    for j in "${selected[@]}"; do [ "$i" != "$j" ] || chosen=1; done
    if [ -n "$reason" ]; then
        echo "$p: kept: $reason"
        if [ "$remove" = 1 ] && [ "$chosen" = 1 ] && [ "$finished" = 0 ]; then failed=1; fi
    elif [ "$remove" = 1 ] && [ "$chosen" = 1 ]; then
        if [ "$dry" = 1 ]; then echo "$p: would remove"
        else
            remove_path=$p
            if [ "$windows_git" = 1 ]; then remove_path=$(wslpath -w "$p"); fi
            if git_here worktree remove "$remove_path"; then echo "$p: removed"
            else
                remaining=$(git_here worktree list --porcelain)
                registered=0
                while IFS= read -r entry; do
                    if [[ $entry = 'worktree '* ]]; then
                        entry_path=$(native_path "${entry#worktree }")
                        if [ "$entry_path" = "$p" ] || [ "$entry_path" -ef "$p" ]; then registered=1; fi
                    fi
                done <<< "$remaining"
                if [ "$registered" = 1 ] && [ -e "$p/.git" ]; then
                    echo "$p: kept: git worktree remove refused"; failed=1
                    continue
                fi
                if [ "$registered" = 1 ]; then
                    echo "$p: removed (its admin entry is left: in use by another process; \"git worktree prune\" clears it later)"
                    continue
                fi
                if [ ! -d "$p" ]; then echo "$p: removed"; continue; fi
                left=$(find "$p" -mindepth 1 -maxdepth 1 -printf '.\n' | wc -l)
                if [ "$left" = 0 ]; then
                    # Git removes this worktree's admin entry even when Windows
                    # refuses the final rmdir. Never prune unrelated entries.
                    rmdir -- "$p" 2>/dev/null || :
                    echo "$p: removed (empty folder left: in use by another process; it can be deleted once that process ends)"
                else
                    echo "$p: partly removed: unregistered leftover holding the files git did not delete; delete this folder by hand once nothing uses it: $p"
                    failed=1
                fi
            fi
        fi
    else echo "$p: removable (clean, pushed, unlocked)"; fi
done
if [ "$remove" = 1 ] && [ "$dry" = 0 ]; then
    . tools/target-dir.sh
    if [ "$rz_target_default" = 1 ] && [ -d "$HOME/.cache" ]; then
        rz_target_base="$(cd "$HOME/.cache" && pwd -P)/${rz_target_base##*/}"
        rz_target_prune
    fi
fi
exit "$failed"
