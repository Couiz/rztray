#!/usr/bin/env bash
# Sourced by build/CI; filesystem effects start at rz_target_prepare.
rz_target_default=0
if [ -z "${CARGO_TARGET_DIR:-}" ]; then
    rz_target_default=1
    CARGO_TARGET_DIR="$HOME/.cache/rztray-target-$(pwd -P | sha256sum | cut -c1-8)"
fi
export CARGO_TARGET_DIR
rz_target_base=$CARGO_TARGET_DIR
# The only names given to a cache above; pruning leaves every other folder alone.
# The letters are listed: a range can match capitals in some locales.
rz_target_name='rztray-target-[0-9abcdef]{8}(-demo)?'

# Replace these functions in hermetic tests after sourcing.
rz_target_mounted() {
    [ -r /proc/self/mountinfo ] || return 1
    awk -v path="$1" '$5 == path {found=1} END {exit !found}' /proc/self/mountinfo
}
rz_target_free_kb() { df -Pk -- "$1" | awk 'END {print $4}'; }
rz_target_number() {
    [[ $2 =~ ^[0-9]+$ && ${#2} -le 6 ]] || {
        echo "target dir: $1 must be a nonnegative integer (at most six digits)" >&2
        return 2
    }
}
rz_target_idle() {
    # Incremental cargo writes may be arbitrarily deep; stop at the first hit.
    local recent
    recent=$(find "$1" -mmin -1440 -print -quit) || return 1
    [ -z "$recent" ]
}
rz_target_prune() {
    [ "$rz_target_default" = 1 ] && [ "${RZ_TARGET_PRUNE:-1}" != 0 ] || return 0
    local cache dir marker owner stamp newest now reason size total=0 trash
    local age=${RZ_TARGET_MAX_AGE_DAYS:-7} cap=${RZ_TARGET_MAX_GB:-40} busy=${RZ_TARGET_BUSY_MINUTES:-60}
    rz_target_number RZ_TARGET_MAX_AGE_DAYS "$age"
    rz_target_number RZ_TARGET_MAX_GB "$cap"
    rz_target_number RZ_TARGET_BUSY_MINUTES "$busy"
    age=$((10#$age * 86400)); cap=$((10#$cap * 1048576)); busy=$((10#$busy * 60))
    cache=$(cd "$HOME/.cache" && pwd -P)
    now=$(date +%s)
    local -a candidates=()
    for trash in "$cache"/.rztray-trash-*; do
        [ -d "$trash" ] && [ ! -L "$trash" ] || continue
        [[ $trash != *$'\n'* ]] || continue
        [[ ${trash##*/} =~ ^\.rztray-trash-([[:alnum:]]{8}|${rz_target_name}\.[0-9]+)$ ]] || continue
        rm -rf -- "$trash"
    done
    for dir in "$cache"/rztray-target-*; do
        [ -d "$dir" ] && [ ! -L "$dir" ] || continue
        [[ $dir != *$'\n'* ]] || continue
        [[ ${dir##*/} =~ ^${rz_target_name}$ ]] || continue
        size=$(du -sk -- "$dir" 2>/dev/null | cut -f1) || continue
        total=$((total + size))
        [ ! "$dir" -ef "$rz_target_base" ] && [ ! "$dir" -ef "$rz_target_base-demo" ] || continue
        marker=$dir/.rztray-checkout
        reason=''
        owner=''
        [ ! -L "$marker" ] || continue
        if [ -f "$marker" ]; then owner=$(cat -- "$marker") || continue; fi
        if [ -n "$owner" ]; then
            [[ $owner = /* ]] || continue
            stamp=$(stat -c %Y -- "$marker") || continue
            if [ ! -d "$owner" ] || [ ! -e "$owner/.git" ]; then
                if [[ $owner =~ ^/mnt/([^/]+)(/|$) ]]; then
                    # Do not age out or evict a cache while its drive is absent.
                    rz_target_mounted "/mnt/${BASH_REMATCH[1]}" || continue
                    reason='checkout gone'
                else
                    reason='checkout gone'
                fi
            fi
            if [ -z "$reason" ] && ((now - stamp > age)); then reason='expired marker'; fi
        else
            [ ! -L "$marker" ] || continue
            newest=$(find "$dir" -maxdepth 1 -printf '%T@\n' 2>/dev/null | sort -nr | head -1) || continue
            stamp=${newest%%.*}
            if rz_target_idle "$dir"; then reason='unmarked, idle over one day'; fi
        fi
        if [ -n "$reason" ]; then
            if rz_target_remove "$dir" "$reason" "$size"; then total=$((total - size)); fi
        else
            candidates+=("$stamp"$'\t'"$size"$'\t'"$dir")
        fi
    done
    while IFS=$'\t' read -r stamp size dir; do
        [ -n "$dir" ] || continue
        ((total > cap)) || break
        ((now - stamp > busy)) || continue
        if rz_target_remove "$dir" 'size cap (LRU)' "$size"; then total=$((total - size)); fi
    done < <(printf '%s\n' "${candidates[@]}" | sort -n)
}
rz_target_remove() {
    local dir=$1 reason=$2 size=$3 trash marker stamp identity owner window=${RZ_TARGET_BUSY_MINUTES:-60}
    # cache is local to the caller. Validate at the deletion boundary.
    [[ ${dir%/*} = "$cache" && ${dir##*/} =~ ^${rz_target_name}$ ]] || return 1
    [ ! "$dir" -ef "$rz_target_base" ] && [ ! "$dir" -ef "$rz_target_base-demo" ] || return 1
    [ -d "$dir" ] && [ ! -L "$dir" ] || return 1
    marker=$dir/.rztray-checkout
    [ ! -L "$marker" ] || return 1
    owner=''
    if [ -f "$marker" ]; then owner=$(cat -- "$marker") || return 1; fi
    if [ "$reason" != 'checkout gone' ]; then
        if [ -n "$owner" ]; then
            stamp=$(stat -c %Y -- "$marker") || return 1
            (($(date +%s) - stamp > 10#$window * 60)) || return 1
        else
            rz_target_idle "$dir" || return 1
        fi
    fi
    # Rename without allocating a directory, even when the disk is full.
    # Never replace/merge a collision, including one created after this check.
    trash="$cache/.rztray-trash-${dir##*/}.$BASHPID"
    [ ! -e "$trash" ] && [ ! -L "$trash" ] || return 1
    identity=$(stat -c '%d:%i' -- "$dir" 2>/dev/null) || return 1
    mv -nT -- "$dir" "$trash" 2>/dev/null || return 1
    # mv -n also succeeds when it skipped a collision. Delete only our inode.
    [ ! -L "$trash" ] && [ "$(stat -c '%d:%i' -- "$trash" 2>/dev/null)" = "$identity" ] || return 1
    rm -rf -- "$trash"
    echo "target prune: $dir: $reason; freed ${size} KiB" >&2
}
rz_target_prepare() {
    [ "$rz_target_default" = 1 ] || return 0
    local dir free marker_tmp minimum=${RZ_MIN_FREE_GB:-10}
    rz_target_number RZ_MIN_FREE_GB "$minimum"
    minimum=$((10#$minimum * 1048576))
    mkdir -p -- "$HOME/.cache"
    rz_target_base="$(cd "$HOME/.cache" && pwd -P)/${rz_target_base##*/}"
    CARGO_TARGET_DIR=$rz_target_base
    rz_target_prune
    for dir in "$rz_target_base" "$rz_target_base-demo"; do
        [ ! -L "$dir" ] && [ ! -L "$dir/.rztray-checkout" ] || {
            echo "target dir: refusing symlink: $dir" >&2; return 2;
        }
        marker_tmp=''
        if ! { mkdir -p -- "$dir" &&
            marker_tmp=$(mktemp "$dir/.rztray-checkout.XXXXXXXX") &&
            pwd -P > "$marker_tmp" &&
            mv -T -- "$marker_tmp" "$dir/.rztray-checkout"; } 2>/dev/null; then
            [ -z "$marker_tmp" ] || rm -f -- "$marker_tmp"
            echo "target dir: insufficient free space or cannot write checkout marker in $dir; build stopped." >&2
            return 2
        fi
    done
    free=$(rz_target_free_kb "$HOME/.cache")
    if ((free < minimum * 2)); then
        echo "target dir: $free KiB free on filesystem holding $HOME/.cache (minimum $minimum KiB)." >&2
        echo "Cache usage: $(du -sh -- "$HOME/.cache" | cut -f1); inspect with du -h; remove finished worktrees with tools/worktrees.sh --remove <name>, or remove unused caches to free more space." >&2
        if ((free < minimum)); then echo 'target dir: insufficient free space; build stopped.' >&2; return 2; fi
        echo 'target dir: warning: free space is below twice the minimum.' >&2
    fi
}
