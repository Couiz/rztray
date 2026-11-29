#!/usr/bin/env bash
# Git access for native clones and Windows worktrees used from WSL.
rz_git() {
    local repo=$1
    shift
    if git -C "$repo" rev-parse --git-dir >/dev/null 2>&1; then
        git -C "$repo" "$@"
    else
        git.exe -C "$(wslpath -w "$repo")" "$@"
    fi
}
