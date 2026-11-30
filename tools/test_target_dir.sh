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
# Pruning only manages names of the shape the script gives a cache, so each
# label below stands for rztray-target-<first 8 hex digits of its sha256>.
cname() { printf 'rztray-target-%s' "$(printf '%s' "$1" | sha256sum | cut -c1-8)"; }
cdir() { printf '%s/%s' "$cache" "$(cname "$1")"; }
make_cache() {
    mkdir -p "$(cdir "$1")"
    printf '%s\n' "$2" > "$(cdir "$1")/.rztray-checkout"
}
gone() { [ ! -e "$(cdir "$1")" ] || { echo "FAIL: $1 survived"; exit 1; }; }
kept() { [ -d "$(cdir "$1")" ] || { echo "FAIL: $1 removed"; exit 1; }; }
# Folders whose names only resemble a cache's are never counted or removed:
# idle for two days, and two of them marked with a missing checkout.
foreign=(notes 0123456 012345678 0123456g ABCDEF01 01234567-demos 01234567.bak $'01234567\n' $'0123\n4567')
for n in "${foreign[@]}"; do
    mkdir -p "$cache/rztray-target-$n/data"
    find "$cache/rztray-target-$n" -exec touch -d '2 days ago' {} +
done
printf '%s\n' "$tmp/missing" > "$cache/rztray-target-notes/.rztray-checkout"
printf '%s\n' "$tmp/missing" > "$cache/rztray-target-"$'01234567\n/.rztray-checkout'
foreign_kept() {
    for n in "${foreign[@]}"; do
        [ -d "$cache/rztray-target-$n/data" ] || { echo "FAIL: foreign folder removed: $n"; exit 1; }
    done
}
make_cache missing "$tmp/missing"
mkdir "$(cdir missing)-demo"
printf '%s\n' "$tmp/missing" > "$(cdir missing)-demo/.rztray-checkout"
make_cache expired "$PWD"
make_cache six-days "$PWD"
touch -d '6 days ago' "$(cdir six-days)/.rztray-checkout"
touch -d '8 days ago' "$(cdir expired)/.rztray-checkout"
mkdir -p "$(cdir legacy)" "$(cdir new)" "$cache/rztray-ci-target" "$cache/unrelated"
touch -d '2 days ago' "$(cdir legacy)"
make_cache unmounted /mnt/rz-test-drive/missing
touch -d '8 days ago' "$(cdir unmounted)/.rztray-checkout"
rz_target_prepare
gone missing; [ ! -e "$(cdir missing)-demo" ]
gone expired; gone legacy; kept new; kept unmounted
foreign_kept
kept six-days
# Pruning itself needs no mktemp allocation on a full disk.
make_cache no-temp "$tmp/missing"
(mktemp() { return 1; }; rz_target_prune)
gone no-temp
# A pre-existing destination must survive untouched; skip this cache.
make_cache collision "$tmp/missing"
(
    trash="$cache/.rztray-trash-$(cname collision).$BASHPID"
    mkdir "$trash"
    echo sentinel > "$trash/held"
    if rz_target_remove "$(cdir collision)" 'checkout gone' 0; then exit 1; fi
    [ "$(cat "$trash/held")" = sentinel ]
)
kept collision
# Also protect a destination that appears during mv's no-clobber window.
make_cache late-collision "$tmp/missing"
(
    trash="$cache/.rztray-trash-$(cname late-collision).$BASHPID"
    mv() { mkdir "${*: -1}"; echo sentinel > "${*: -1}/held"; command mv "$@"; }
    if rz_target_remove "$(cdir late-collision)" 'checkout gone' 0; then exit 1; fi
    [ "$(cat "$trash/held")" = sentinel ]
)
kept late-collision
# Pin the default cap and busy window with injected sizes, no allocation.
# A foreign folder of the same size must not count towards the cap.
make_cache cap-old "$PWD"; make_cache cap-busy "$PWD"
touch -d '61 minutes ago' "$(cdir cap-old)/.rztray-checkout"
touch -d '59 minutes ago' "$(cdir cap-busy)/.rztray-checkout"
du() {
    if [ "$1" = -sk ] && [[ ${*: -1} = "$(cdir cap-old)" || ${*: -1} = "$(cdir cap-busy)" || ${*: -1} = */rztray-target-notes ]]; then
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
mkdir -p "$(cdir idle-young)/a" "$(cdir idle-old)/a"
find "$(cdir idle-young)" -exec touch -d '23 hours ago' {} +
find "$(cdir idle-old)" -exec touch -d '25 hours ago' {} +
rz_target_prune
kept idle-young; gone idle-old
# Prune must precede writes, and protect current dirs with absent/empty markers.
(
    rm -f "$rz_target_base/.rztray-checkout"
    : > "$rz_target_base-demo/.rztray-checkout"
    find "$rz_target_base" "$rz_target_base-demo" -exec touch -d '8 days ago' {} +
    make_cache before-write "$tmp/missing"
    before_write=$(cdir before-write)
    # Canonicalizing .cache also uses pwd: only require pruning for marker writes.
    pwd() {
        if [ "$PWD" = "$tmp/checkout" ]; then
            [ ! -e "$before_write" ] || return 1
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
touch -d '3 hours ago' "$(cdir oldest)/.rztray-checkout"
touch -d '2 hours ago' "$(cdir older)/.rztray-checkout"
# Inject sizes to exercise LRU ordering without allocating gigabytes.
du() {
    if [ "$1" = -sk ] && [[ ${*: -1} = "$(cdir oldest)" || ${*: -1} = "$(cdir older)" ]]; then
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
ln -s "$tmp/outside" "$(cdir link)"
rz_target_prune
[ -f "$tmp/outside/sentinel" ]
[ -L "$(cdir link)" ]
# Malformed and symlinked markers never authorize deletion.
make_cache relative relative/path
make_cache empty ''
touch -d '8 days ago' "$(cdir relative)/.rztray-checkout" "$(cdir empty)/.rztray-checkout"
mkdir "$(cdir marker-link)"
ln -s "$tmp/outside/sentinel" "$(cdir marker-link)/.rztray-checkout"
RZ_TARGET_MAX_GB=0 rz_target_prune
kept relative; kept empty; kept marker-link
# Empty markers use the unmarked rule, including nested activity.
mkdir -p "$(cdir empty)/a/b"
touch "$(cdir empty)/a/b/recent"
find "$(cdir empty)" -maxdepth 2 -exec touch -d '2 days ago' {} +
RZ_TARGET_MAX_GB=0 rz_target_prune
kept empty
find "$(cdir empty)" -exec touch -d '2 days ago' {} +
rz_target_prune
gone empty
# A deeply nested incremental write protects an otherwise old legacy cache.
mkdir -p "$(cdir deep)/a/b"
touch "$(cdir deep)/a/b/recent"
touch -d '2 days ago' "$(cdir deep)" "$(cdir deep)/a" "$(cdir deep)/a/b"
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
touch -d '2 hours ago' "$(cdir refreshed)/.rztray-checkout"
mkdir -p "$(cdir refreshed-legacy)/a/b"
touch "$(cdir refreshed-legacy)/a/b/file"
find "$(cdir refreshed-legacy)" -exec touch -d '2 days ago' {} +
eval "$(declare -f rz_target_remove | sed '1s/rz_target_remove/original_remove/')"
rz_target_remove() {
    if [ "$1" = "$(cdir refreshed)" ]; then touch "$1/.rztray-checkout"; fi
    if [ "$1" = "$(cdir refreshed-legacy)" ]; then touch "$1/a/b/file"; fi
    original_remove "$@"
}
RZ_TARGET_MAX_GB=0 rz_target_prune
kept refreshed
kept refreshed-legacy
unset -f rz_target_remove
eval "$(declare -f original_remove | sed '1s/original_remove/rz_target_remove/')"
# Direct callers cannot delete outside the cache or the target name namespace.
outside="$tmp/$(cname outside)"
mkdir "$outside" "$cache/not-a-target"
for protected in "$outside" "$cache/not-a-target" "$cache/rztray-target-notes"; do
    if rz_target_remove "$protected" 'checkout gone' 0; then exit 1; fi
done
[ -d "$outside" ]; [ -d "$cache/not-a-target" ]
# Observe the boundary even when mv itself would happen to refuse a symlink.
mv() { echo attempted >> "$tmp/move-attempt"; return 1; }
for protected in "$outside" "$cache/not-a-target" "$cache/rztray-target-notes" "$rz_target_base" "$(cdir link)" "$(cdir marker-link)"; do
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
interrupted="$cache/.rztray-trash-$(cname interrupted)"
mkdir -p "$interrupted.123" "$interrupted-demo.123" "$cache/.rztray-trash-unrelated" "$cache/.rztray-trash-rztray-target-notes.123"
ln -s "$tmp/outside" "$cache/.rztray-trash-$(cname link).123"
rz_target_prune
gone disabled; [ ! -d "$interrupted.123" ]; [ ! -d "$interrupted-demo.123" ]
[ -d "$cache/.rztray-trash-unrelated" ]; [ -d "$cache/.rztray-trash-rztray-target-notes.123" ]
[ -L "$cache/.rztray-trash-$(cname link).123" ]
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
foreign_kept
echo 'ok   target dir lifecycle'
