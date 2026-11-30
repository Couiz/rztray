#!/usr/bin/env bash
# Builds the Windows exes in WSL from the Windows checkout.
#
# Cargo's target dir stays on the Linux filesystem: writing it to /mnt/c is
# about 8x slower for a cold build. Every checkout (clone or worktree) gets
# its own, $HOME/.cache/rztray-target-<first 8 hex digits of the sha256 of
# its real path>, so checkouts never share build output. CARGO_TARGET_DIR
# overrides it and skips cache management. The demo adds -demo. Default caches
# expire after 7 days and are capped at 40 GiB (recent builds protected).
# Less than 10 GiB free stops the build. The script prints the dir it uses.
#
# From the checkout's root, in PowerShell or Git Bash (wsl starts in the folder
# it is run from; add -d <distro> when your default distro is another one):
#   wsl -- bash tools/build.sh [options]
#
# Options:
#   --test     also run `cargo test --workspace` (as CI does)
#   --clippy   also run clippy, for the host and the Windows target, with -D warnings
#   --fmt      first run `cargo fmt --all --check` (as CI does)
#   --win-tests  also build the tests for Windows, without running them: the
#              #[cfg(windows)] ones only run there. Cargo prints each test exe.
#   --install  copy the exes to %LOCALAPPDATA%\Programs\rztray, restarting rztray; repoints
#              an old ...\Programs\razer-debloated autostart entry, keeps that folder (tools/install.sh)
#   --demo     build only the demo rztray (feature `demo`: simulated devices, screenshots)
#              in its own target dir, copied to target-demo\rztray-demo.exe; --test and
#              --clippy then run with the feature. Never installed.
set -euo pipefail

usage() { sed -n '1d; /^#/!q; s/^# \{0,1\}//p' "$0"; }

test=0 clippy=0 install=0 demo=0 fmt=0 win_tests=0
for arg in "$@"; do
    case $arg in
        --test) test=1 ;;
        --clippy) clippy=1 ;;
        --fmt) fmt=1 ;;
        --win-tests) win_tests=1 ;;
        --install) install=1 ;;
        --demo) demo=1 ;;
        -h | --help) usage; exit 0 ;;
        *) echo "unknown option: $arg" >&2; usage >&2; exit 2 ;;
    esac
done

# An exported CDPATH would send the relative cd elsewhere, and make it print.
unset CDPATH
cd "$(dirname "$0")/.."
. tools/target-dir.sh
rz_target_prepare
out="$CARGO_TARGET_DIR/x86_64-pc-windows-gnu/release"

if [ "$fmt" = 1 ]; then
    cargo fmt --all --check
fi

# The demo: its own target dir, so it never replaces the release exes.
if [ "$demo" = 1 ]; then
    if [ "$install" = 1 ]; then
        echo "--demo builds the demo, which is never installed; drop --install" >&2
        exit 2
    fi
    export CARGO_TARGET_DIR="$CARGO_TARGET_DIR-demo"
    out="$CARGO_TARGET_DIR/x86_64-pc-windows-gnu/release"
    echo "Target dir: $CARGO_TARGET_DIR"
    cargo win -p rztray --features rztray/demo
    if [ "$test" = 1 ]; then
        cargo test --workspace --features rztray/demo
    fi
    if [ "$clippy" = 1 ]; then
        cargo clippy --workspace --all-targets --features rztray/demo -- -D warnings
        cargo clippy --workspace --all-targets --features rztray/demo --target x86_64-pc-windows-gnu -- -D warnings
    fi
    if [ "$win_tests" = 1 ]; then
        cargo test --workspace --features rztray/demo --target x86_64-pc-windows-gnu --no-run
    fi
    mkdir -p target-demo
    cp "$out/rztray.exe" target-demo/rztray-demo.exe
    echo "demo in $(wslpath -w target-demo/rztray-demo.exe)"
    echo "run it with --demo all-pages [--lang pl] [--theme dark|light] [--shots <folder>]"
    exit 0
fi

echo "Target dir: $CARGO_TARGET_DIR"
cargo win
if [ "$test" = 1 ]; then
    cargo test --workspace
fi
if [ "$clippy" = 1 ]; then
    cargo clippy --workspace --all-targets -- -D warnings
    cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu -- -D warnings
fi
if [ "$win_tests" = 1 ]; then
    cargo test --workspace --target x86_64-pc-windows-gnu --no-run
fi

echo "exes in $(wslpath -w "$out")"
if [ "$install" = 1 ]; then
    . tools/install.sh
    install_rztray "$out"
fi
