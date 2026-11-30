#!/usr/bin/env bash
# Tests tools/install.sh (build.sh --install) against temporary folders, with
# everything that touches Windows (PowerShell, the registry, processes,
# wslpath) stubbed. Never touches the real install. Runs in WSL or Linux:
#   bash tools/test_install.sh
# Where powershell.exe (WSL) or else pwsh (PowerShell 7, as on CI) is on
# PATH, it also runs the real PowerShell scripts with the process, launch and
# registry cmdlets replaced by stubs, to check that awkward paths reach them
# intact. Without either it prints a notice and only checks the script text.
# RZ_TEST_POWERSHELL=0 skips that part; RZ_TEST_POWERSHELL=require (CI)
# fails without either.
set -euo pipefail
unset CDPATH

here="$(cd "$(dirname "$0")" && pwd)"
root="$(mktemp -d)"
trap 'rm -rf "$root"' EXIT
fails=0
fail() {
    echo "FAIL $*"
    fails=$((fails + 1))
}

# ---- scenarios with the Windows-facing functions stubbed ----------------------------
#
# One scenario: $1 its name, $2 a function preparing the state, $3 one
# checking it, $4 `ok` or `fails` (the expected outcome of the install). The
# state lives under $sim: c/ is drive C:, appdata.txt what the application
# data lookup returns (absent: the default), run.txt the Run value (kind and
# text on two lines; absent: none), running the folder of the running
# instance (absent: none), log.txt the stubbed calls that change something.
# Each scenario runs twice; the second run must change nothing.

APPDATA_DEFAULT='C:\Users\u\AppData\Local'
appdata_win() { cat "$sim/appdata.txt" 2>/dev/null || echo "$APPDATA_DEFAULT"; }
# The stub of wslpath: C:\x\y -> $sim/c/x/y; fails for anything else.
sim_unix() {
    case $1 in
        C:\\* | C:) local p=${1#C:}; echo "$sim/c${p//\\//}" | tr -s / ;;
        *) return 1 ;;
    esac
}
NEW_WIN() { echo "$(appdata_win)\\Programs\\rztray"; }
OLD_WIN() { echo "$(appdata_win)\\Programs\\razer-debloated"; }
new() { sim_unix "$(NEW_WIN)"; }
old() { sim_unix "$(OLD_WIN)"; }

# Everything under c/ (type, path, link target, file contents), except the
# new folder and the two exes in it: what the install must never change.
snapshot() {
    local skip skip_exe skip_ctl
    skip="./${1#"$sim/c/"}"
    skip_exe="$skip/rztray.exe" skip_ctl="$skip/rzctl.exe"
    (
        cd "$sim/c"
        find . -mindepth 1 ! -path "$skip" ! -path "$skip_exe" ! -path "$skip_ctl" \
            ! -path "$skip_exe/*" -printf '%y %p -> %l\n' | LC_ALL=C sort
        find . -type f ! -path "$skip_exe" ! -path "$skip_ctl" -print0 | LC_ALL=C sort -z |
            xargs -0 -r md5sum
    )
}
# Everything the install may change: the whole of c/ and the Run value.
state() {
    (cd "$sim/c" && find . -printf '%y %p -> %l\n' | LC_ALL=C sort &&
        find . -type f -print0 | LC_ALL=C sort -z | xargs -0 -r md5sum)
    cat "$sim/run.txt" 2>/dev/null || echo "(no run value)"
}

scenario() {
    local name=$1 setup=$2 check=$3 expect=$4 rc pass before after
    sim="$root/$name"
    mkdir -p "$sim/c" "$sim/out"
    echo built-rztray >"$sim/out/rztray.exe"
    echo built-rzctl >"$sim/out/rzctl.exe"
    "$setup"
    [ -e "$sim/no_appdata" ] || mkdir -p "$(sim_unix "$(appdata_win)" 2>/dev/null || echo "$sim/c")/Programs"
    before="$(snapshot "$(new 2>/dev/null || echo "$sim/c/none")")"
    for pass in 1 2; do
        : >"$sim/log.txt"
        set +e
        (
            set -e
            cd "$sim"
            . "$here/install.sh"
            to_unix() {
                [ ! -e "$sim/to_unix_fails" ] || return 1
                [ ! -e "$sim/to_unix_root" ] || { echo /mnt/c/; return; }
                if [ -e "$sim/to_unix_relative" ]; then
                    local p
                    p="$(sim_unix "$1")" && echo "${p#"$sim/"}"
                    return
                fi
                sim_unix "$1"
            }
            win_localappdata() { appdata_win; }
            win_close_rztray() {
                if [ -f "$sim/running" ]; then
                    rm "$sim/running"
                    echo close >>"$sim/log.txt"
                    echo "closed the running rztray"
                else
                    echo "no rztray running"
                fi
            }
            win_start_rztray() {
                if [ -f "$sim/running" ]; then
                    echo "rztray is already running; not starting another"
                else
                    echo "start $1" >>"$sim/log.txt"
                    echo "$1" >"$sim/running"
                    echo "started $1\\rztray.exe"
                fi
            }
            win_run_get() { cat "$sim/run.txt" 2>/dev/null || true; }
            win_run_set() {
                echo "set $1" >>"$sim/log.txt"
                printf '%s\n%s\n' "$1" "$2" >"$sim/run.txt"
            }
            install_rztray "$sim/out"
        ) >"$sim/output$pass.txt" 2>&1
        rc=$?
        set -e
        if { [ "$expect" = ok ] && [ "$rc" != 0 ]; } || { [ "$expect" = fails ] && [ "$rc" = 0 ]; }; then
            fail "$name: pass $pass exited with $rc, expected $expect; its output:"
            cat "$sim/output$pass.txt"
            return
        fi
        after="$(snapshot "$(new 2>/dev/null || echo "$sim/c/none")")"
        if [ "$after" != "$before" ]; then
            fail "$name (pass $pass): something outside the new folder's exes changed:"
            diff <(echo "$before") <(echo "$after") || true
            return
        fi
        if [ -n "$(find "$root" -name 'rzpwned*' -print -quit)" ]; then
            fail "$name (pass $pass): path text was run as code"
            return
        fi
        if [ "$pass" = 1 ]; then
            state1="$(state)"
        elif [ "$(state)" != "$state1" ] || grep -q '^set' "$sim/log.txt"; then
            fail "$name: the second run changed something; its output:"
            cat "$sim/output2.txt"
            return
        fi
        if ! (sim=$sim pass=$pass "$check"); then
            fail "$name (pass $pass); its output:"
            cat "$sim/output$pass.txt"
            return
        fi
    done
    echo "ok   $name"
}

out() { cat "$sim/output$pass.txt"; }
installed() {
    [ "$(cat "$(new)/rztray.exe")" = built-rztray ] && [ "$(cat "$(new)/rzctl.exe")" = built-rzctl ]
}
running_from() { [ "$(cat "$sim/running" 2>/dev/null)" = "$1" ]; }
run_is() { [ "$(cat "$sim/run.txt")" = "$(printf '%s\n%s' "$1" "$2")" ]; }
says_old_unused() {
    out | grep -qF "the old folder $(OLD_WIN) is no longer used; delete it by hand" &&
        ! out | grep -q 'autostart still points'
}
# The Run value still mentions the old folder: says so, and not that it can go.
says_run_in_old() {
    out | grep -qF "autostart still points into the old folder $(OLD_WIN): $(tail -1 "$sim/run.txt")" &&
        out | grep -q '"Start with Windows" off and on' && ! out | grep -q 'no longer used'
}
no_old_notice() { ! out | grep -q 'old folder'; }
nothing_done() { [ ! -s "$sim/log.txt" ] && out | grep -q 'nothing was changed'; }
first_closes() { [ "$pass" != 1 ] || [ "$(head -1 "$sim/log.txt")" = close ]; }

# An ordinary old folder with extra files and a subfolder.
make_old() {
    mkdir -p "$(old)/sub"
    echo old-rztray >"$(old)/rztray.exe"
    echo old-rzctl >"$(old)/rzctl.exe"
    echo mine >"$(old)/notes.txt"
    echo deep >"$(old)/sub/keep.txt"
}

# ---- A: the old folder is never touched; D: the Run entry -----------------------------

# No old folder, no Run entry, nothing running.
setup_fresh() { :; }
check_fresh() {
    installed && running_from "$(NEW_WIN)" && [ ! -e "$(old)" ] && [ ! -e "$sim/run.txt" ] &&
        out | grep -q 'no autostart entry' && no_old_notice
}
scenario fresh setup_fresh check_fresh ok

# The old folder (with extra files) running, its quoted REG_SZ Run entry.
setup_old_running() {
    make_old
    OLD_WIN >"$sim/running"
    printf 'String\n"%s\\rztray.exe"\n' "$(OLD_WIN)" >"$sim/run.txt"
}
check_old_running() {
    installed && running_from "$(NEW_WIN)" && first_closes &&
        run_is String "\"$(NEW_WIN)\\rztray.exe\"" && says_old_unused &&
        if [ "$pass" = 1 ]; then out | grep -q 'autostart entry repointed (String)'; else
            out | grep -q 'autostart entry already starts'
        fi
}
scenario old-running setup_old_running check_old_running ok

# The old folder is a symlink to another folder holding files; an unquoted
# REG_EXPAND_SZ entry with arguments, in other case.
setup_old_symlink() {
    mkdir -p "$sim/c/elsewhere/real"
    echo old-rztray >"$sim/c/elsewhere/real/rztray.exe"
    echo mine >"$sim/c/elsewhere/real/notes.txt"
    mkdir -p "$(dirname "$(old)")"
    ln -s "$sim/c/elsewhere/real" "$(old)"
    printf 'ExpandString\n%s\\RZTRAY.EXE --minimized %%TEMP%%\\x\n' "$(OLD_WIN | tr a-z A-Z)" >"$sim/run.txt"
}
check_old_symlink() {
    installed && [ -L "$(old)" ] && says_old_unused &&
        run_is ExpandString "$(NEW_WIN)\\rztray.exe --minimized %TEMP%\\x"
}
scenario old-symlink setup_old_symlink check_old_symlink ok

# Entries that must stay as they are: a helper exe in the old folder, a
# lookalike folder, a longer file name, the new folder, somewhere else, and
# a value that is not a string.
run_entry_kept() { KEPT_ENTRY=$1 KEPT_KIND=${2:-String}; }
setup_kept() { make_old; printf '%s\n%s\n' "$KEPT_KIND" "$KEPT_ENTRY" >"$sim/run.txt"; }
check_kept() {
    installed && run_is "$KEPT_KIND" "$KEPT_ENTRY" && ! grep -q '^set' "$sim/log.txt" &&
        out | grep -q 'autostart entry \(already starts\|does not start\|is a\)' &&
        if [[ ${KEPT_ENTRY,,} == *'\programs\razer-debloated\'* ]]; then says_run_in_old; else says_old_unused; fi
}
i=0
for entry in \
    '"C:\Users\u\AppData\Local\Programs\razer-debloated\helper.exe"' \
    'C:\Users\u\AppData\Local\Programs\razer-debloated\helper.exe --x' \
    '"C:\Users\u\AppData\Local\Programs\razer-debloated-old\rztray.exe"' \
    'C:\Users\u\AppData\Local\Programs\razer-debloated-old\rztray.exe' \
    'C:\Users\u\AppData\Local\Programs\razer-debloated\rztray.exe2.exe' \
    '"C:\Users\u\AppData\Local\Programs\razer-debloated\rztray.exe2"' \
    'C:\Users\u\AppData\Local\Programs\razer-debloated\sub\rztray.exe' \
    '"C:\Users\u\AppData\Local\Programs\rztray\rztray.exe" --x' \
    'c:\users\u\appdata\local\programs\RZTRAY\rztray.exe' \
    '"D:\tools\rztray.exe"'; do
    run_entry_kept "$entry"
    i=$((i + 1))
    scenario "run-kept-$i" setup_kept check_kept ok
done
run_entry_kept 'C:\Users\u\AppData\Local\Programs\razer-debloated\rztray.exe' DWord
scenario run-kept-dword setup_kept check_kept ok
# The old exe through %LOCALAPPDATA%, quoted and not: not repointed, so the
# old folder is still needed and the notice says how to fix the entry.
run_entry_kept '"%LOCALAPPDATA%\Programs\razer-debloated\rztray.exe"' ExpandString
scenario run-kept-env-quoted setup_kept check_kept ok
run_entry_kept '%localappdata%\programs\Razer-Debloated\rztray.exe --x' ExpandString
scenario run-kept-env-unquoted setup_kept check_kept ok

# A quoted entry in other case, with arguments.
setup_run_case() { printf 'String\n"%s\\RZTRAY.EXE" --x\n' "$(OLD_WIN | tr a-z A-Z)" >"$sim/run.txt"; }
check_run_case() { installed && run_is String "\"$(NEW_WIN)\\rztray.exe\" --x"; }
scenario run-quoted-case setup_run_case check_run_case ok

# A Run entry with arguments into the old folder after it was removed by hand.
setup_run_only() { printf 'String\n%s\\rztray.exe -a "b c"\n' "$(OLD_WIN)" >"$sim/run.txt"; }
check_run_only() {
    installed && run_is String "$(NEW_WIN)\\rztray.exe -a \"b c\"" && no_old_notice
}
scenario run-only setup_run_only check_run_only ok

# The new folder already there and running, with a file of its own.
setup_new_present() {
    mkdir -p "$(new)"
    echo stale >"$(new)/rztray.exe"
    echo mine >"$(new)/settings.txt"
    NEW_WIN >"$sim/running"
}
check_new_present() { installed && running_from "$(NEW_WIN)" && first_closes; }
scenario new-present setup_new_present check_new_present ok

# ---- B: validation before any change ------------------------------------------------

check_refused() { nothing_done && [ ! -e "$(new 2>/dev/null || echo /nonexistent)" ]; }
i=0
for bad in '' 'Users\u\AppData\Local' 'C:' 'C:\' 'C:\//' 'C:\\' 'C:/' '\\server\share\Local' \
    'C:\Users\u\..\..\Windows' 'C:\Users\.\u' 'C:\Users\u\AppData\Local\..' 'C:\Users\u\/.\/x'; do
    setup_bad() {
        printf '%s' "$bad" >"$sim/appdata.txt"
        mkdir -p "$sim/c/Users/u/AppData/Local/Programs/razer-debloated"
        echo old >"$sim/c/Users/u/AppData/Local/Programs/razer-debloated/rztray.exe"
        echo 'C:\Users\u\AppData\Local\Programs\razer-debloated' >"$sim/running"
        printf 'String\nC:\\Users\\u\\AppData\\Local\\Programs\\razer-debloated\\rztray.exe\n' >"$sim/run.txt"
    }
    i=$((i + 1))
    scenario "refuse-appdata-$i" setup_bad check_refused fails
done
# The path conversion fails.
setup_no_unix() { setup_old_running; touch "$sim/to_unix_fails"; }
check_no_unix() { nothing_done && running_from "$(OLD_WIN)"; }
scenario refuse-conversion setup_no_unix check_no_unix fails
# The conversion returns a relative path, or a mount root.
setup_relative_unix() { setup_old_running; touch "$sim/to_unix_relative"; }
scenario refuse-relative-conversion setup_relative_unix check_no_unix fails
setup_root_unix() { setup_old_running; touch "$sim/to_unix_root"; }
scenario refuse-mount-root-conversion setup_root_unix check_no_unix fails
# Repeated and trailing separators are dropped.
setup_separators() { printf '%s' 'C:\Users\\x\\' >"$sim/appdata.txt"; }
check_separators() {
    installed && running_from 'C:\Users\x\Programs\rztray' && [ -f "$sim/c/Users/x/Programs/rztray/rztray.exe" ]
}
scenario separators setup_separators check_separators ok
# The install folder is a link to the old one, or one of its exes a link to
# a file elsewhere: refused, nothing written through them.
setup_new_old_link() { setup_old_running; ln -s "$(old)" "$(new)"; }
scenario refuse-new-link-to-old setup_new_old_link check_no_unix fails
setup_exe_link() {
    setup_old_running
    mkdir -p "$(new)" "$sim/c/elsewhere"
    echo theirs >"$sim/c/elsewhere/$LINKED"
    ln -s "$sim/c/elsewhere/$LINKED" "$(new)/$LINKED"
}
for LINKED in rztray.exe rzctl.exe; do
    scenario "refuse-$LINKED-link" setup_exe_link check_no_unix fails
done
# The application data folder does not exist.
setup_no_appdata() { echo 'C:\Users\nobody\Local' >"$sim/appdata.txt"; touch "$sim/no_appdata"; }
check_no_appdata() { nothing_done && [ ! -e "$sim/c/Users/nobody" ]; }
scenario refuse-missing-appdata setup_no_appdata check_no_appdata fails
# Programs is a link out of the application data folder.
setup_programs_link() {
    mkdir -p "$sim/c/Users/u/AppData/Local" "$sim/c/outside"
    ln -s "$sim/c/outside" "$sim/c/Users/u/AppData/Local/Programs"
}
check_programs_link() { nothing_done && [ -z "$(ls -A "$sim/c/outside")" ]; }
scenario refuse-programs-link setup_programs_link check_programs_link fails

# The converted-path check on its own (the scenarios above also refuse a
# mount root through the containment check).
if (
    . "$here/install.sh"
    for p in / // /mnt /mnt/ /mnt/c /mnt/c/ //mnt//c// '' c/Users mnt/c/Users; do
        ! unix_path_ok "$p" || { echo "accepted '$p'"; exit 1; }
    done
    for p in /mnt/c/Users /mnt/c/Users/ /home/u; do
        unix_path_ok "$p" || { echo "refused '$p'"; exit 1; }
    done
) >"$root/unix-path-ok.txt" 2>&1; then echo "ok   converted-path-check"; else
    fail "converted-path-check: $(cat "$root/unix-path-ok.txt")"
fi

# ---- E: a failed copy leaves an app running -------------------------------------------

# Only the old install: the copy fails (rztray.exe in the new folder is a
# folder), so the old one is started again and the Run entry kept.
setup_copy_fails_old() {
    setup_old_running
    mkdir -p "$(new)/rztray.exe"
}
check_copy_fails_old() {
    running_from "$(OLD_WIN)" && first_closes && run_is String "\"$(OLD_WIN)\\rztray.exe\"" &&
        ! grep -q '^set' "$sim/log.txt" && out | grep -q 'could not copy' &&
        out | grep -qF "started $(OLD_WIN)\\rztray.exe"
}
scenario copy-fails-old setup_copy_fails_old check_copy_fails_old fails

# Nothing installed and the copy fails: nothing to start, and it says so.
setup_copy_fails_none() { mkdir -p "$(new)/rztray.exe"; }
check_copy_fails_none() { [ ! -e "$sim/running" ] && out | grep -q 'no installed rztray.exe to start'; }
scenario copy-fails-none setup_copy_fails_none check_copy_fails_none fails

# The new install exists and the copy of rzctl.exe fails: the existing new
# one is started again.
setup_copy_fails_new() {
    setup_old_running
    mkdir -p "$(new)/rzctl.exe"
    echo prev >"$(new)/rztray.exe"
}
check_copy_fails_new() { running_from "$(NEW_WIN)" && run_is String "\"$(OLD_WIN)\\rztray.exe\""; }
scenario copy-fails-new setup_copy_fails_new check_copy_fails_new fails

# No built exes: refused before anything happens.
setup_no_build() { setup_old_running; rm "$sim/out/rztray.exe"; }
check_no_build() { nothing_done && running_from "$(OLD_WIN)"; }
scenario refuse-no-build setup_no_build check_no_build fails

# ---- C: awkward characters in the paths (bash side) ---------------------------------

AWKWARD=(
    'C:\Users\Jan Kowalski\AppData\Local'
    'C:\Users\Zażółć Gęślą\AppData\Local'
    "C:\\Users\\O'Brien\\AppData\\Local"
    'C:\Users\$name\AppData\Local'
    'C:\Users\$(New-Item rzpwned1)\AppData\Local'
    "C:\\Users\\\$('rz'+'pwned2') ’x‘ \`\$env:TEMP\\AppData\\Local"
)
i=0
for a in "${AWKWARD[@]}"; do
    setup_awkward() {
        printf '%s' "$a" >"$sim/appdata.txt"
        setup_old_running
        printf 'ExpandString\n"%s\\rztray.exe" --x\n' "$(OLD_WIN)" >"$sim/run.txt"
    }
    check_awkward() {
        installed && running_from "$(NEW_WIN)" && says_old_unused &&
            run_is ExpandString "\"$(NEW_WIN)\\rztray.exe\" --x"
    }
    i=$((i + 1))
    scenario "awkward-path-$i" setup_awkward check_awkward ok
done

# ---- C: the real PowerShell scripts, cmdlets stubbed ---------------------------------
#
# powershell.exe is replaced by a function that keeps the decoded script,
# checks that no path text is in it, and (where the real one exists) runs it
# with Get-Process, Start-Process, Get-Item, New-ItemProperty and New-Item
# replaced by stubs that print their arguments.

b64() { printf '%s' "$1" | base64 -w0; }
ps_tests() {
    local have_ps=0 ps_cmd='' path exe value got
    if [ "${RZ_TEST_POWERSHELL:-1}" != 0 ]; then
        for ps_cmd in powershell.exe pwsh ''; do
            [ -z "$ps_cmd" ] || ! command -v "$ps_cmd" >/dev/null 2>&1 || break
        done
        [ -z "$ps_cmd" ] || have_ps=1
    fi
    if [ "$have_ps" = 0 ] && [ "${RZ_TEST_POWERSHELL:-}" = require ]; then
        fail "powershell-quoting: RZ_TEST_POWERSHELL=require, but neither powershell.exe nor pwsh is on PATH"
        return
    fi
    (
        set -e
        . "$here/install.sh"
        cd "$root"
        PS_VALUE='' PS_KIND=''
        powershell.exe() {
            local script prelude
            script="$(printf '%s' "${!#}" | base64 -d | iconv -f utf-16le -t utf-8)"
            printf '%s\n' "$script" >"$root/ps-last.txt"
            for t in Kowalski Zażółć "O'Brien" '$name' rzpwned "’x‘" '$env:TEMP'; do
                if grep -qF -- "$t" "$root/ps-last.txt"; then
                    echo "path text '$t' is in the PowerShell script" >&2
                    return 1
                fi
            done
            [ "$have_ps" = 1 ] || return 0
            prelude=$(
                cat <<EOF
\$StubValue = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('$(b64 "$PS_VALUE")'))
\$StubKind = '$PS_KIND'
EOF
                cat <<'EOF'
function Get-Process { }
function New-Item { 'STUB New-Item (path text run as code)' }
function Start-Process { param([string]$FilePath, [string]$WorkingDirectory) 'STUB Start-Process|' + $FilePath + '|' + $WorkingDirectory }
function New-ItemProperty { [CmdletBinding()] param([string]$LiteralPath, [string]$Name, [string]$PropertyType, [string]$Value, [switch]$Force)
    [Console]::Out.WriteLine('STUB New-ItemProperty|' + $LiteralPath + '|' + $Name + '|' + $PropertyType + '|' + $Value) }
function Get-Item { [CmdletBinding()] param([string]$LiteralPath)
    $o = New-Object psobject
    $o | Add-Member ScriptMethod GetValueNames { , @('rztray') }
    $o | Add-Member ScriptMethod GetValueKind { param($n) $StubKind }
    $o | Add-Member ScriptMethod GetValue { param($n, $d, $opt) if ($opt -eq 'DoNotExpandEnvironmentNames') { $StubValue } else { 'EXPANDED' } }
    $o }
EOF
            )
            script="$(printf '%s\n%s\n' "$prelude" "$script" | iconv -f utf-8 -t utf-16le | base64 -w0)"
            command "$ps_cmd" -NoProfile -NonInteractive -EncodedCommand "$script"
        }
        for a in "${AWKWARD[@]}"; do
            path="$a\\Programs\\rztray"
            exe="$path\\rztray.exe"
            value="\"$exe\" --x %TEMP%"
            got="$(win_start_rztray "$path")" || { echo "start: $got"; exit 1; }
            if [ "$have_ps" = 1 ] && [ "$got" != "STUB Start-Process|$exe|$path"$'\n'"started $exe" ]; then
                printf 'start %s:\n%s\n' "$path" "$got"
                exit 1
            fi
            PS_VALUE=$value PS_KIND=ExpandString
            got="$(win_run_get)" || { echo "get: $got"; exit 1; }
            if [ "$have_ps" = 1 ] && [ "$got" != "ExpandString"$'\n'"$value" ]; then
                printf 'get %s:\n%s\n' "$path" "$got"
                exit 1
            fi
            got="$(win_run_set ExpandString "$value")" || { echo "set: $got"; exit 1; }
            if [ "$have_ps" = 1 ] && [ "$got" != "STUB New-ItemProperty|HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Run|rztray|ExpandString|$value" ]; then
                printf 'set %s:\n%s\n' "$path" "$got"
                exit 1
            fi
        done
    ) >"$root/ps-output.txt" 2>&1 || {
        fail "PowerShell quoting; its output:"
        cat "$root/ps-output.txt"
        return
    }
    if [ "$have_ps" = 1 ]; then
        echo "ok   powershell-quoting (real PowerShell: $ps_cmd, cmdlets stubbed)"
    else
        echo "ok   powershell-quoting (scripts checked only)"
        echo "NOTICE: the PowerShell scripts were not run: no powershell.exe or pwsh on PATH, or RZ_TEST_POWERSHELL=0"
    fi
}
ps_tests

if [ "$fails" -gt 0 ]; then
    echo "$fails scenario(s) failed"
    exit 1
fi
echo "all install scenarios passed"
