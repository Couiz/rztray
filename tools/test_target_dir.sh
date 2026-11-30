#!/usr/bin/env bash
# Hermetic cache lifecycle checks: no cargo, network, or real home access.
set -euo pipefail
unset CDPATH
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
export HOME="$tmp/home with spaces"
mkdir -p "$HOME/.cache" "$tmp/checkout"
mkdir "$tmp/checkout/.git"
mkdir -p "$tmp/entry/tools"
cp "$here/build.sh" "$here/ci.sh" "$here/git.sh" "$here/target-dir.sh" "$tmp/entry/tools/"
env -u CARGO_TARGET_DIR bash "$tmp/entry/tools/build.sh" --help > "$tmp/help"
grep -q 'Never installed' "$tmp/help"
env -u CARGO_TARGET_DIR bash "$tmp/entry/tools/ci.sh" --list > "$tmp/list"
[ -z "$(find "$HOME/.cache" -mindepth 1 -print -quit)" ]
# An exported CDPATH must not send build.sh's cd into another folder.
mkdir -p "$tmp/decoy/tools" "$tmp/bin"
printf '#!/usr/bin/env bash\necho "cargo $* in $PWD"\n' > "$tmp/bin/cargo"
printf '#!/usr/bin/env bash\necho "$2"\n' > "$tmp/bin/wslpath"
chmod +x "$tmp/bin/cargo" "$tmp/bin/wslpath"
(cd "$tmp/entry" && CDPATH="$tmp/decoy" CARGO_TARGET_DIR="$tmp/cdpath-target" PATH="$tmp/bin:$PATH" bash tools/build.sh) > "$tmp/cdpath"
grep -Fxq "cargo win in $tmp/entry" "$tmp/cdpath"
if grep -Fq "$tmp/decoy" "$tmp/cdpath"; then exit 1; fi
cd "$tmp/checkout"
unset CARGO_TARGET_DIR
. "$here/target-dir.sh"
rz_target_free_kb() { echo "${free_kb:-999999999}"; }
rz_target_mounted() { [ "${mounted:-0}" = 1 ]; }
cache=$HOME/.cache
make_cache() {
    mkdir -p "$cache/rztray-target-$1"
    printf '%s\n' "$2" > "$cache/rztray-target-$1/.rztray-checkout"
}
gone() { [ ! -e "$cache/rztray-target-$1" ] || { echo "FAIL: $1 survived"; exit 1; }; }
kept() { [ -d "$cache/rztray-target-$1" ] || { echo "FAIL: $1 removed"; exit 1; }; }
make_cache 'gone space' "$tmp/missing"
make_cache expired "$PWD"
make_cache six-days "$PWD"
touch -d '6 days ago' "$cache/rztray-target-six-days/.rztray-checkout"
touch -d '8 days ago' "$cache/rztray-target-expired/.rztray-checkout"
mkdir -p "$cache/rztray-target-legacy" "$cache/rztray-target-new" "$cache/rztray-ci-target" "$cache/unrelated"
touch -d '2 days ago' "$cache/rztray-target-legacy"
make_cache unmounted /mnt/rz-test-drive/missing
touch -d '8 days ago' "$cache/rztray-target-unmounted/.rztray-checkout"
rz_target_prepare
gone 'gone space'; gone expired; gone legacy; kept new; kept unmounted
kept six-days
# Pruning itself needs no mktemp allocation on a full disk.
make_cache no-temp "$tmp/missing"
(mktemp() { return 1; }; rz_target_prune)
gone no-temp
# A pre-existing destination must survive untouched; skip this cache.
make_cache collision "$tmp/missing"
(
    trash="$cache/.rztray-trash-rztray-target-collision.$BASHPID"
    mkdir "$trash"
    echo sentinel > "$trash/held"
    if rz_target_remove "$cache/rztray-target-collision" 'checkout gone' 0; then exit 1; fi
    [ "$(cat "$trash/held")" = sentinel ]
)
kept collision
# Also protect a destination that appears during mv's no-clobber window.
make_cache late-collision "$tmp/missing"
(
    trash="$cache/.rztray-trash-rztray-target-late-collision.$BASHPID"
    mv() { mkdir "${*: -1}"; echo sentinel > "${*: -1}/held"; command mv "$@"; }
    if rz_target_remove "$cache/rztray-target-late-collision" 'checkout gone' 0; then exit 1; fi
    [ "$(cat "$trash/held")" = sentinel ]
)
kept late-collision
make_cache $'newline\ncache' "$tmp/missing"
rz_target_prepare
kept $'newline\ncache'
# Pin the default cap and busy window with injected sizes, no allocation.
make_cache cap-old "$PWD"; make_cache cap-busy "$PWD"
touch -d '61 minutes ago' "$cache/rztray-target-cap-old/.rztray-checkout"
touch -d '59 minutes ago' "$cache/rztray-target-cap-busy/.rztray-checkout"
du() {
    if [ "$1" = -sk ] && [[ ${*: -1} = *rztray-target-cap-* ]]; then
        printf '%s\t%s\n' "$cap_size" "${*: -1}"
    else command du "$@"; fi
}
cap_size=19000000
rz_target_prune
kept cap-old; kept cap-busy
cap_size=22000000
rz_target_prune
gone cap-old; kept cap-busy
RZ_TARGET_MAX_GB=0 rz_target_prune
kept cap-busy
unset -f du
# Default legacy idle cutoff is one day, including nested writes.
mkdir -p "$cache/rztray-target-idle-young/a" "$cache/rztray-target-idle-old/a"
find "$cache/rztray-target-idle-young" -exec touch -d '23 hours ago' {} +
find "$cache/rztray-target-idle-old" -exec touch -d '25 hours ago' {} +
rz_target_prune
kept idle-young; gone idle-old
# Prune must precede writes, and protect current dirs with absent/empty markers.
(
    rm -f "$rz_target_base/.rztray-checkout"
    : > "$rz_target_base-demo/.rztray-checkout"
    find "$rz_target_base" "$rz_target_base-demo" -exec touch -d '8 days ago' {} +
    make_cache before-write "$tmp/missing"
    # Canonicalizing .cache also uses pwd: only require pruning for marker writes.
    pwd() {
        if [ "$PWD" = "$tmp/checkout" ]; then
            [ ! -e "$cache/rztray-target-before-write" ] || return 1
        fi
        command pwd "$@"
    }
    RZ_TARGET_MAX_GB=0 rz_target_prepare
    [ -s "$rz_target_base/.rztray-checkout" ]
    [ -s "$rz_target_base-demo/.rztray-checkout" ]
)
# Inject ENOSPC at the marker writer; check the public error and exit status.
rc=0
(
    pwd() { if [ "$PWD" = "$tmp/checkout" ]; then echo 'pwd: write error: No space left on device' >&2; return 1; fi; command pwd "$@"; }
    rz_target_prepare
) > "$tmp/marker-failure" 2>&1 || rc=$?
[ "$rc" = 2 ]
grep -q 'insufficient free space.*build stopped' "$tmp/marker-failure"
if grep -q 'pwd: write error' "$tmp/marker-failure"; then exit 1; fi
[ "$(cat "$rz_target_base/.rztray-checkout")" = "$PWD" ]
# A temp allocation failure preserves the existing marker too.
(
    mktemp() { return 1; }
    if rz_target_prepare; then exit 1; else [ "$?" = 2 ]; fi
    [ "$(cat "$rz_target_base/.rztray-checkout")" = "$PWD" ]
)
# With no old marker, a failed write must not leave an empty public marker.
(
    rm -f "$rz_target_base/.rztray-checkout"
    pwd() { if [ "$PWD" = "$tmp/checkout" ]; then return 1; fi; command pwd "$@"; }
    if rz_target_prepare; then exit 1; else [ "$?" = 2 ]; fi
    [ ! -e "$rz_target_base/.rztray-checkout" ]
)
rz_target_prepare
[ -f "$rz_target_base/.rztray-checkout" ]
[ -f "$rz_target_base-demo/.rztray-checkout" ]
[ "$(cat "$rz_target_base/.rztray-checkout")" = "$PWD" ]
mounted=1
rz_target_prune
gone unmounted
make_cache oldest "$PWD"; make_cache older "$PWD"; make_cache busy "$PWD"
touch -d '3 hours ago' "$cache/rztray-target-oldest/.rztray-checkout"
touch -d '2 hours ago' "$cache/rztray-target-older/.rztray-checkout"
# Inject sizes to exercise LRU ordering without allocating gigabytes.
du() {
    if [ "$1" = -sk ] && [[ ${*: -1} = *rztray-target-old* ]]; then
        printf '600000\t%s\n' "${*: -1}"
    else command du "$@"; fi
}
RZ_TARGET_MAX_GB=1 rz_target_prune
gone oldest; kept older; kept busy
RZ_TARGET_MAX_GB=0 rz_target_prune
gone oldest; gone older; kept busy
[ -d "$rz_target_base" ]
[ -d "$rz_target_base-demo" ]
[ -d "$cache/rztray-ci-target" ]
[ -d "$cache/unrelated" ]
unset -f du
mkdir -p "$tmp/outside"
echo sentinel > "$tmp/outside/sentinel"
ln -s "$tmp/outside" "$cache/rztray-target-link"
rz_target_prune
[ -f "$tmp/outside/sentinel" ]
[ -L "$cache/rztray-target-link" ]
# Malformed and symlinked markers never authorize deletion.
make_cache relative relative/path
make_cache empty ''
touch -d '8 days ago' "$cache/rztray-target-relative/.rztray-checkout" "$cache/rztray-target-empty/.rztray-checkout"
mkdir "$cache/rztray-target-marker-link"
ln -s "$tmp/outside/sentinel" "$cache/rztray-target-marker-link/.rztray-checkout"
RZ_TARGET_MAX_GB=0 rz_target_prune
kept relative; kept empty; kept marker-link
# Empty markers use the unmarked rule, including nested activity.
mkdir -p "$cache/rztray-target-empty/a/b"
touch "$cache/rztray-target-empty/a/b/recent"
find "$cache/rztray-target-empty" -maxdepth 2 -exec touch -d '2 days ago' {} +
RZ_TARGET_MAX_GB=0 rz_target_prune
kept empty
find "$cache/rztray-target-empty" -exec touch -d '2 days ago' {} +
rz_target_prune
gone empty
# A deeply nested incremental write protects an otherwise old legacy cache.
mkdir -p "$cache/rztray-target-deep/a/b"
touch "$cache/rztray-target-deep/a/b/recent"
touch -d '2 days ago' "$cache/rztray-target-deep" "$cache/rztray-target-deep/a" "$cache/rztray-target-deep/a/b"
RZ_TARGET_MAX_GB=0 rz_target_prune
kept deep
# Current protection must hold independently of the busy window.
touch -d '8 days ago' "$rz_target_base/.rztray-checkout" "$rz_target_base-demo/.rztray-checkout"
RZ_TARGET_MAX_GB=0 rz_target_prune
[ -d "$rz_target_base" ]; [ -d "$rz_target_base-demo" ]
# Every reason except missing checkout honors the busy window, including age=0.
make_cache just-used "$PWD"
sleep 1
RZ_TARGET_MAX_AGE_DAYS=0 rz_target_prune
kept just-used
# Simulate a build starting after the scan, while the removal boundary waits.
make_cache refreshed "$PWD"
touch -d '2 hours ago' "$cache/rztray-target-refreshed/.rztray-checkout"
mkdir -p "$cache/rztray-target-refreshed-legacy/a/b"
touch "$cache/rztray-target-refreshed-legacy/a/b/file"
find "$cache/rztray-target-refreshed-legacy" -exec touch -d '2 days ago' {} +
eval "$(declare -f rz_target_remove | sed '1s/rz_target_remove/original_remove/')"
rz_target_remove() {
    if [[ $1 = *-refreshed ]]; then touch "$1/.rztray-checkout"; fi
    if [[ $1 = *-refreshed-legacy ]]; then touch "$1/a/b/file"; fi
    original_remove "$@"
}
RZ_TARGET_MAX_GB=0 rz_target_prune
kept refreshed
kept refreshed-legacy
unset -f rz_target_remove
eval "$(declare -f original_remove | sed '1s/original_remove/rz_target_remove/')"
# Direct callers cannot delete outside the cache or the target name namespace.
mkdir "$tmp/rztray-target-outside" "$cache/not-a-target"
if rz_target_remove "$tmp/rztray-target-outside" 'checkout gone' 0; then exit 1; fi
if rz_target_remove "$cache/not-a-target" 'checkout gone' 0; then exit 1; fi
[ -d "$tmp/rztray-target-outside" ]; [ -d "$cache/not-a-target" ]
# Observe the boundary even when mv itself would happen to refuse a symlink.
mv() { echo attempted >> "$tmp/move-attempt"; return 1; }
for protected in "$tmp/rztray-target-outside" "$cache/not-a-target" "$rz_target_base" "$cache/rztray-target-link" "$cache/rztray-target-marker-link"; do
    if rz_target_remove "$protected" 'checkout gone' 0; then exit 1; fi
done
[ ! -e "$tmp/move-attempt" ]
unset -f mv
# A locked empty checkout folder no longer counts as a checkout.
mkdir "$tmp/empty-owner"
make_cache empty-owner "$tmp/empty-owner"
rz_target_prune
gone empty-owner
make_cache disabled "$tmp/missing"
RZ_TARGET_PRUNE=0 rz_target_prune
kept disabled
mkdir -p "$cache/.rztray-trash-rztray-target-interrupted.123" "$cache/.rztray-trash-unrelated"
ln -s "$tmp/outside" "$cache/.rztray-trash-rztray-target-link.123"
rz_target_prune
gone disabled; [ ! -d "$cache/.rztray-trash-rztray-target-interrupted.123" ]
[ -d "$cache/.rztray-trash-unrelated" ]
[ -L "$cache/.rztray-trash-rztray-target-link.123" ]
[ -f "$tmp/outside/sentinel" ]
# Caller override exempts all lifecycle management, even the space check.
make_cache override-victim "$tmp/missing"
(
    export CARGO_TARGET_DIR="$tmp/custom"
    . "$here/target-dir.sh"
    free_kb=0
    rz_target_prepare
    [ ! -e "$CARGO_TARGET_DIR" ]
)
kept override-victim
free_kb=0
rc=0
(rz_target_prepare) > "$tmp/stop" 2>&1 || rc=$?
[ "$rc" = 2 ]; grep -q 'build stopped' "$tmp/stop"
free_kb=15000000
rz_target_prepare > "$tmp/warn" 2>&1
grep -q 'warning' "$tmp/warn"
# Two pruners can race over the same removable directories and stale trash.
for n in {1..10}; do make_cache "race-$n" "$tmp/missing"; done
(rz_target_prune) & a=$!
(rz_target_prune) & b=$!
wait "$a"; wait "$b"
for n in {1..10}; do gone "race-$n"; done
echo 'ok   target dir lifecycle'
