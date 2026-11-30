#!/usr/bin/env bash
# Release helper, used by .github/workflows/release.yml and runnable locally
# (Linux/WSL: bash, python3, sha256sum). Run it from the repository root.
#
#   bash tools/release.sh check [TAG] [NOTES_FILE]
#       Reads the workspace version from Cargo.toml and checks it: it must be
#       a semantic version X.Y.Z or X.Y.Z-PRE (a pre-release, e.g.
#       0.2.0-pre.1; no build metadata), TAG (when given) must be "v" + that
#       version, and CHANGELOG.md must have a "## [X.Y.Z]" section with some
#       text, which is written to NOTES_FILE (when given).
#       Prints "version=...", "tag=..." and "prerelease=true|false" lines
#       (the workflow appends them to $GITHUB_OUTPUT).
#
#   bash tools/release.sh package EXE_DIR OUT_DIR
#       Packages EXE_DIR/{rztray,rzctl}.exe into OUT_DIR, which must be empty
#       or missing: rztray.exe, rzctl.exe, rztray-X.Y.Z-windows-x64.zip (both
#       exes, LICENSE and README.md at the zip's root) and SHA256SUMS (one
#       `sha256sum` line per other file, LF, no paths). Checks first that the
#       FileVersion and ProductVersion strings of each exe's version resource
#       are exactly the Cargo version, and that each exe's load configuration
#       tells Windows to take its imported DLLs from System32 only.
#
#   bash tools/release.sh release-flags VERSION [LATEST_TAG]
#       Prints the `gh release create` flags that say whether VERSION becomes
#       the latest release: "--prerelease --latest=false" for a pre-release,
#       "--latest" when VERSION is higher than LATEST_TAG (the tag vX.Y.Z of
#       the current latest release; empty or missing: there is none), else
#       "--latest=false", so an older version published last never takes
#       "latest" from a newer one.
set -euo pipefail
# An exported CDPATH would send a relative cd elsewhere, and make it print.
unset CDPATH

die() { echo "release.sh: $*" >&2; exit 1; }

# A semantic version without build metadata: X.Y.Z or X.Y.Z-PRE. Numbers have
# no leading zeros; PRE is dot-separated identifiers, each a number (no
# leading zeros) or made of letters, digits and hyphens with at least one
# letter or hyphen.
num='(0|[1-9][0-9]*)'
pre_id="($num|[0-9A-Za-z-]*[A-Za-z-][0-9A-Za-z-]*)"
semver_re="^${num}[.]${num}[.]${num}(-${pre_id}([.]${pre_id})*)?$"

# The `version` of [workspace.package] in Cargo.toml.
cargo_version() {
    local v
    v=$(awk '
        { sub(/\r$/, "") }
        /^\[/ { in_pkg = ($0 == "[workspace.package]") ; next }
        in_pkg && /^version[ \t]*=/ {
            sub(/^version[ \t]*=[ \t]*"/, ""); sub(/".*$/, ""); print; exit
        }' Cargo.toml)
    [ -n "$v" ] || die "no version in [workspace.package] of Cargo.toml"
    printf '%s\n' "$v"
}

# The body of CHANGELOG.md's "## [VERSION]" section, up to the next "## "
# heading or link definition, without CRs and without the blank (or
# whitespace-only) lines at its ends. Empty when the section has no text.
changelog_section() {
    awk -v want="## [$1]" '
        { sub(/\r$/, "") }
        index($0, "## ") == 1 {
            if (found) exit
            if ($0 == want || index($0, want " ") == 1) { found = 1; next }
        }
        found && /^\[[^]]*\]: / { exit }
        found {
            line[++n] = $0
            if ($0 ~ /[^ \t]/) { if (!first) first = n; last = n }
        }
        END { if (first) for (i = first; i <= last; i++) print line[i] }' CHANGELOG.md
}

# cargo_version, checked: only a semantic version goes on into tags, file
# names and the workflow's outputs.
release_version() {
    local v
    v=$(cargo_version)
    [[ $v =~ $semver_re ]] ||
        die "Cargo.toml version $v is not X.Y.Z or X.Y.Z-PRE (semantic versioning, no build metadata)"
    printf '%s\n' "$v"
}

cmd_check() {
    local tag=${1:-} notes=${2:-} version prerelease body
    version=$(release_version)
    if [ -n "$tag" ] && [ "$tag" != "v$version" ]; then
        die "tag $tag does not match the Cargo.toml version $version (expected v$version)"
    fi
    [ -f CHANGELOG.md ] || die "no CHANGELOG.md"
    body=$(changelog_section "$version")
    [ -n "$body" ] || die "CHANGELOG.md has no (or an empty) \"## [$version]\" section"
    if [ -n "$notes" ]; then printf '%s\n' "$body" > "$notes"; fi
    prerelease=false
    case $version in *-*) prerelease=true ;; esac
    echo "version=$version"
    echo "tag=v$version"
    echo "prerelease=$prerelease"
}

cmd_package() {
    [ $# -eq 2 ] || die "usage: release.sh package EXE_DIR OUT_DIR"
    local exe_dir=$1 out=$2 version zip f
    version=$(release_version)
    for f in rztray.exe rzctl.exe; do
        [ -f "$exe_dir/$f" ] || die "missing $exe_dir/$f"
    done
    for f in LICENSE README.md; do
        [ -f "$f" ] || die "missing $f"
    done
    if [ -e "$out" ] && [ -n "$(ls -A "$out")" ]; then
        die "$out is not empty"
    fi
    # The exes' VERSIONINFO (res/winres.rs) holds the version as String
    # structures: wLength, wValueLength, wType (1: text), the UTF-16LE key and
    # its NUL, padding to 4 bytes, the UTF-16LE value and its NUL.
    # This is a sanity check on exes this same run built, against a stale
    # or mislabelled artifact: it scans the file for those structures and
    # requires every one found to hold the Cargo version. It does not walk
    # the PE resource directory, so it is no proof for a file that was
    # tampered with (a detached resource section still passes, a look-alike
    # record elsewhere fails).
    python3 -I - "$version" "$exe_dir/rztray.exe" "$exe_dir/rzctl.exe" <<'PY'
import struct, sys
version, paths = sys.argv[1], sys.argv[2:]

def values(data, key):
    needle = (key + "\0").encode("utf-16-le")
    found = []
    at = data.find(needle)
    while at >= 0:
        start = at - 6
        if start >= 0:
            length, _, kind = struct.unpack_from("<HHH", data, start)
            end = start + length
            value_at = start + ((6 + len(needle) + 3) & ~3)
            if kind == 1 and value_at < end <= len(data):
                raw = data[value_at:end]
                for i in range(0, len(raw) - 1, 2):
                    if raw[i:i + 2] == b"\0\0":
                        found.append(raw[:i].decode("utf-16-le", "replace"))
                        break
        at = data.find(needle, at + 1)
    return found

for path in paths:
    data = open(path, "rb").read()
    for key in ("FileVersion", "ProductVersion"):
        got = values(data, key)
        if not got:
            sys.exit(f"release.sh: {path}: no {key} string in the version resource")
        if any(v != version for v in got):
            sys.exit(f"release.sh: {path}: {key} is {', '.join(map(repr, got))}, not {version!r}")
PY
    # The exes ask Windows to resolve the DLLs they import from System32
    # only, never from their own folder: DependentLoadFlags in the PE load
    # configuration (crates/rzsys/src/os/image.rs). GNU ld writes that
    # directory only since binutils 2.45 and an older one leaves it out
    # without a word, so it is looked for here, in the 64-bit image's
    # headers: data directory 10, a structure of at least 148 bytes (a
    # shorter one Windows ignores) with LOAD_LIBRARY_SEARCH_SYSTEM32 (0x800)
    # at offset 78.
    python3 -I - "$exe_dir/rztray.exe" "$exe_dir/rzctl.exe" <<'PY'
import struct, sys

def dependent_load_flags(data):
    if data[:2] != b"MZ":
        return None
    (pe,) = struct.unpack_from("<I", data, 0x3C)
    if data[pe:pe + 4] != b"PE\0\0":
        return None
    (sections,) = struct.unpack_from("<H", data, pe + 6)
    (optional_size,) = struct.unpack_from("<H", data, pe + 20)
    optional = pe + 24
    if struct.unpack_from("<H", data, optional)[0] != 0x20B:
        return None
    (directories,) = struct.unpack_from("<I", data, optional + 108)
    if directories <= 10:
        return None
    rva, size = struct.unpack_from("<II", data, optional + 112 + 10 * 8)
    table = optional + optional_size
    for i in range(sections):
        _, address, raw_size, raw = struct.unpack_from("<IIII", data, table + 40 * i + 8)
        at = rva - address
        if 0 <= at and at + size <= raw_size and size >= 148:
            config = data[raw + at:raw + at + size]
            if len(config) == size and struct.unpack_from("<I", config)[0] == size:
                return struct.unpack_from("<H", config, 78)[0]
    return None

for path in sys.argv[1:]:
    try:
        flags = dependent_load_flags(open(path, "rb").read())
    except struct.error:
        flags = None
    if flags != 0x800:
        found = "none" if flags is None else f"DependentLoadFlags {flags:#x}"
        sys.exit(f"release.sh: {path}: no load configuration that takes imported DLLs from System32 only "
                 f"(found: {found}; want 0x800). Was it linked with binutils older than 2.45?")
PY
    mkdir -p "$out"
    cp "$exe_dir/rztray.exe" "$exe_dir/rzctl.exe" "$out/"
    zip="rztray-$version-windows-x64.zip"
    python3 -I - "$out/$zip" "$exe_dir/rztray.exe" "$exe_dir/rzctl.exe" LICENSE README.md <<'PY'
import os, sys, zipfile
dest, files = sys.argv[1], sys.argv[2:]
with zipfile.ZipFile(dest, "w", zipfile.ZIP_DEFLATED) as z:
    for path in files:
        z.write(path, os.path.basename(path))
PY
    (cd "$out" && sha256sum rztray.exe rzctl.exe "$zip" > SHA256SUMS)
    echo "packaged $version into $out:"
    (cd "$out" && ls -l)
}

# Whether decimal number $1 > $2 (no leading zeros, any length).
num_gt() {
    [ ${#1} -ne ${#2} ] && { [ ${#1} -gt ${#2} ]; return; }
    [[ $1 > $2 ]]
}

# Whether stable version $1 (X.Y.Z) is higher than version $2 (X.Y.Z or
# X.Y.Z-PRE, which is lower than X.Y.Z), both valid.
stable_newer() {
    local a=$1 b=${2%%-*} i
    local -a x y
    IFS=. read -ra x <<< "$a"
    IFS=. read -ra y <<< "$b"
    for i in 0 1 2; do
        num_gt "${x[i]}" "${y[i]}" && return 0
        num_gt "${y[i]}" "${x[i]}" && return 1
    done
    # Same X.Y.Z: higher only than a pre-release of it.
    [ "$b" != "$2" ]
}

cmd_release_flags() {
    if [ $# -lt 1 ] || [ $# -gt 2 ]; then die "usage: release.sh release-flags VERSION [LATEST_TAG]"; fi
    local version=$1 latest=${2:-}
    [[ $version =~ $semver_re ]] || die "version $version is not a semantic version"
    case $version in *-*) echo "--prerelease --latest=false"; return ;; esac
    if [ -z "$latest" ]; then echo "--latest"; return; fi
    [[ $latest == v* && ${latest#v} =~ $semver_re ]] ||
        die "the latest release's tag $latest is not vX.Y.Z or vX.Y.Z-PRE"
    if stable_newer "$version" "${latest#v}"; then echo "--latest"; else echo "--latest=false"; fi
}

case ${1:-} in
    check) shift; cmd_check "$@" ;;
    package) shift; cmd_package "$@" ;;
    release-flags) shift; cmd_release_flags "$@" ;;
    *) die "usage: release.sh check [TAG] [NOTES_FILE] | package EXE_DIR OUT_DIR | release-flags VERSION [LATEST_TAG]" ;;
esac
