# shellcheck shell=bash
# The install step of tools/build.sh --install, sourced by it (and by
# tools/test_install.sh, which replaces the win_* and path functions with
# stubs and runs the logic against temporary folders).
#
# install_rztray <dir with the built exes>:
#   - looks up %LOCALAPPDATA% and checks it before changing anything;
#   - closes the running rztray (WM_CLOSE, killed after 5 s);
#   - copies rztray.exe and rzctl.exe to %LOCALAPPDATA%\Programs\rztray;
#   - then repoints the autostart entry (HKCU Run value `rztray`) if its
#     executable is exactly the old %LOCALAPPDATA%\Programs\razer-debloated\
#     rztray.exe, keeping its arguments and its registry kind;
#   - refuses an install folder that is a link or the old folder, and exes
#     in it that are links;
#   - never deletes the old folder: if the autostart entry still mentions
#     it (in a form not repointed), says so and how to fix it; otherwise,
#     if it is still there, says it is no longer used and can be deleted;
#   - on exit, whatever happened, starts rztray unless one is running (a
#     second instance opens the settings window): from the new folder once
#     the copy succeeded, before that from whichever install exists.
# Every step is a no-op when there is nothing to do, so it can run again.

RZ_OLD_NAME=razer-debloated
RZ_NEW_NAME=rztray

# Runs a PowerShell script passed on stdin (encoded, so no quoting issues).
# The arguments are name/value pairs: each becomes a PowerShell variable
# holding the value, carried as base64 so no text of it is ever parsed as
# PowerShell. Use the variables as they are (`-FilePath $exe`, or
# 'text ' + $exe), never inside an expandable "..." string.
# With -EncodedCommand, progress records and errors reach stderr as CLIXML:
# turn progress off, and make the first error print as plain text and exit 1.
# Output is UTF-8, so non-ASCII paths survive.
pwsh_run() {
    local defs='' script
    while [ $# -ge 2 ]; do
        defs+="\$$1 = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('$(printf '%s' "$2" | base64 -w0)'))"$'\n'
        shift 2
    done
    script="$({
        cat <<'EOF'
$ProgressPreference = "SilentlyContinue"
$ErrorActionPreference = "Stop"
trap { [Console]::Error.WriteLine($_); exit 1 }
[Console]::OutputEncoding = [Text.Encoding]::UTF8
EOF
        printf '%s' "$defs"
        cat
    } | iconv -f utf-8 -t utf-16le | base64 -w0)"
    powershell.exe -NoProfile -NonInteractive -EncodedCommand "$script" | tr -d '\r'
}

# ---- what touches Windows (stubbed by the test) ---------------------------------

to_unix() { wslpath -u "$1"; }

win_localappdata() {
    echo '[Environment]::GetFolderPath("LocalApplicationData")' | pwsh_run
}

# Asks the running rztray to close (WM_CLOSE to its hidden window, so it
# removes its tray icon), then kills it if it hasn't exited after 5 s.
# Prints what it did.
win_close_rztray() {
    pwsh_run <<'EOF'
$u = Add-Type -PassThru -Name U -Namespace RzBuild -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)]
public static extern IntPtr FindWindowW(string cls, string title);
[DllImport("user32.dll")]
public static extern bool PostMessageW(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);
'@
if (-not (Get-Process rztray -ErrorAction SilentlyContinue)) { "no rztray running"; exit 0 }
$h = $u::FindWindowW('rztray', [NullString]::Value)
if ($h -ne [IntPtr]::Zero) { [void]$u::PostMessageW($h, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) }
Get-Process rztray -ErrorAction SilentlyContinue | Wait-Process -Timeout 5 -ErrorAction SilentlyContinue
if (Get-Process rztray -ErrorAction SilentlyContinue) {
    Get-Process rztray -ErrorAction SilentlyContinue |
        Stop-Process -Force -PassThru -ErrorAction SilentlyContinue |
        Wait-Process -Timeout 5 -ErrorAction SilentlyContinue
    "killed the running rztray (it did not close within 5 s)"
} else {
    "closed the running rztray"
}
exit 0
EOF
}

# Starts rztray.exe from the folder $1 (Windows path) unless one is running.
win_start_rztray() {
    pwsh_run dir "$1" <<'EOF'
if (Get-Process rztray -ErrorAction SilentlyContinue) {
    "rztray is already running; not starting another"
} else {
    $exe = $dir + '\rztray.exe'
    Start-Process -FilePath $exe -WorkingDirectory $dir
    'started ' + $exe
}
EOF
}

# The autostart entry as two lines, its kind (String, ExpandString, ...)
# and its raw text, environment variables left unexpanded; nothing when
# there is none.
win_run_get() {
    pwsh_run <<'EOF'
$k = Get-Item -LiteralPath 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -ErrorAction SilentlyContinue
if ($k -and ($k.GetValueNames() -contains 'rztray')) {
    [string]$k.GetValueKind('rztray')
    [string]$k.GetValue('rztray', $null, 'DoNotExpandEnvironmentNames')
}
EOF
}

# Writes the autostart entry: kind $1 (String or ExpandString), text $2.
win_run_set() {
    pwsh_run kind "$1" value "$2" <<'EOF'
New-ItemProperty -LiteralPath 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name rztray -PropertyType $kind -Value $value -Force | Out-Null
EOF
}

# ---- the logic ---------------------------------------------------------------------

# Prints the Run command line $1 with its executable replaced by $3, when
# that executable is exactly $2 (compared ignoring case, as Windows does),
# quoted or not; the quotes and any arguments after it are kept. Prints
# nothing otherwise.
run_entry_repointed() {
    local value=$1 from=$2 to=$3 n=${#2} exe next
    if [ "${value:0:1}" = '"' ]; then
        exe=${value:1:n}
        if [ "${exe,,}" = "${from,,}" ] && [ "${value:n+1:1}" = '"' ]; then
            printf '"%s%s\n' "$to" "${value:n+1}"
        fi
    else
        exe=${value:0:n}
        next=${value:n:1}
        if [ "${exe,,}" = "${from,,}" ] && { [ -z "$next" ] || [ "$next" = ' ' ] || [ "$next" = $'\t' ]; }; then
            printf '%s%s\n' "$to" "${value:n}"
        fi
    fi
}

# Repoints the autostart entry from the old exe $1 to the new one $2
# (Windows paths), keeping its kind; leaves any other entry alone.
migrate_run_entry() {
    local old_exe=$1 new_exe=$2 raw kind value repointed
    if ! raw="$(win_run_get)"; then
        echo "could not read the autostart entry; left as is" >&2
        return 1
    fi
    if [ -z "$raw" ]; then
        echo "no autostart entry; left as is"
        return 0
    fi
    kind=${raw%%$'\n'*}
    value=''
    if [[ $raw == *$'\n'* ]]; then
        value=${raw#*$'\n'}
    fi
    case $kind in
        String | ExpandString) ;;
        *)
            echo "autostart entry is a $kind value, not a string; left as is"
            return 0
            ;;
    esac
    if [ -n "$(run_entry_repointed "$value" "$new_exe" "$new_exe")" ]; then
        echo "autostart entry already starts $new_exe"
        return 0
    fi
    repointed="$(run_entry_repointed "$value" "$old_exe" "$new_exe")"
    if [ -z "$repointed" ]; then
        echo "autostart entry does not start $old_exe; left as is: $value"
        return 0
    fi
    if ! win_run_set "$kind" "$repointed"; then
        echo "could not write the autostart entry; left as is: $value" >&2
        return 1
    fi
    echo "autostart entry repointed ($kind): $value -> $repointed"
}

# The folder whose rztray.exe the exit trap starts (Windows and Unix path),
# empty for none.
RZ_START_WIN=''
RZ_START_UNIX=''

# The exit trap: starts the chosen rztray.exe unless one is running.
start_rztray_on_exit() {
    if [ -n "$RZ_START_WIN" ] && [ -f "$RZ_START_UNIX/rztray.exe" ]; then
        win_start_rztray "$RZ_START_WIN"
    else
        echo "no installed rztray.exe to start"
    fi
}

# A converted path is usable: absolute, and not / or a mount root /mnt/<x>.
unix_path_ok() {
    local p
    p="$(printf '%s' "$1" | tr -s /)"
    [[ $p == /* ]] && ! [[ ${p%/} =~ ^(/mnt(/[^/]*)?)?$ ]]
}

install_fail() {
    echo "install: $*; nothing was changed" >&2
    return 1
}

install_rztray() {
    local out=$1 appdata appdata_unix appdata_real new_real new_win old_win new old run
    # Look everything up and check it before changing anything.
    if [ ! -f "$out/rztray.exe" ] || [ ! -f "$out/rzctl.exe" ]; then
        install_fail "no rztray.exe and rzctl.exe in $out"
        return 1
    fi
    if ! appdata="$(win_localappdata)"; then
        install_fail "could not look up the local application data folder"
        return 1
    fi
    # Repeated and trailing separators dropped, then: an absolute path on a
    # drive, not the drive root, one line, and no . or .. component.
    appdata="$(printf '%s\n' "$appdata" | sed -e 's#[\\/]\+#\\#g' -e 's#\\$##')"
    if ! [[ $appdata =~ ^[A-Za-z]:\\[^\\] ]] || [[ $appdata == *$'\n'* ]] ||
        [[ "\\$appdata\\" =~ \\\.\.?\\ ]]; then
        install_fail "unusable local application data folder '$appdata'"
        return 1
    fi
    new_win="$appdata\\Programs\\$RZ_NEW_NAME"
    old_win="$appdata\\Programs\\$RZ_OLD_NAME"
    if ! appdata_unix="$(to_unix "$appdata")" || [ -z "$appdata_unix" ] ||
        ! new="$(to_unix "$new_win")" || [ -z "$new" ] ||
        ! old="$(to_unix "$old_win")" || ! unix_path_ok "$appdata_unix" ||
        ! unix_path_ok "$new" || ! unix_path_ok "$old"; then
        install_fail "could not convert the paths under $appdata"
        return 1
    fi
    if [ ! -d "$appdata_unix" ] || ! appdata_real="$(realpath -e -- "$appdata_unix")" ||
        ! new_real="$(realpath -m -- "$new")"; then
        install_fail "$appdata ($appdata_unix) is not a folder"
        return 1
    fi
    case $new_real in
        "$appdata_real"/?*) ;;
        *)
            install_fail "$new_win resolves to $new_real, outside $appdata_real"
            return 1
            ;;
    esac
    # Never write through a link or into the old installation.
    if [ -L "$new" ] || [ "$new_real" = "$(realpath -m -- "$old")" ]; then
        install_fail "$new_win is a link or the old folder"
        return 1
    fi
    if [ -L "$new/rztray.exe" ] || [ -L "$new/rzctl.exe" ]; then
        install_fail "rztray.exe or rzctl.exe in $new_win is a link"
        return 1
    fi

    # Whatever happens from here on, leave rztray running: the install
    # there is until the new one is copied.
    if [ -f "$new/rztray.exe" ]; then
        RZ_START_WIN=$new_win RZ_START_UNIX=$new
    elif [ -f "$old/rztray.exe" ]; then
        RZ_START_WIN=$old_win RZ_START_UNIX=$old
    fi
    trap start_rztray_on_exit EXIT
    win_close_rztray
    if ! mkdir -p -- "$new" || ! cp -- "$out/rztray.exe" "$out/rzctl.exe" "$new/"; then
        echo "install: could not copy the exes to $new_win" >&2
        return 1
    fi
    RZ_START_WIN=$new_win RZ_START_UNIX=$new
    echo "installed to $new_win"
    # The Run entry even without the old folder: it may name a removed one.
    migrate_run_entry "$old_win\\rztray.exe" "$new_win\\rztray.exe" || return 1
    # An entry into the old folder in another form (%LOCALAPPDATA%, another
    # exe) is left alone, so the old folder may still be needed.
    if ! run="$(win_run_get)"; then
        echo "could not read the autostart entry again" >&2
        return 1
    fi
    if [[ ${run,,} == *"\\programs\\$RZ_OLD_NAME\\"* ]]; then
        echo "autostart still points into the old folder $old_win: ${run#*$'\n'}"
        echo "it was not changed, as it is not the plain path rztray writes; to fix it, turn"
        echo "\"Start with Windows\" off and on in rztray's settings (that writes the running exe's path)"
    elif [ -e "$old" ] || [ -L "$old" ]; then
        echo "the old folder $old_win is no longer used; delete it by hand when you like"
    fi
}
