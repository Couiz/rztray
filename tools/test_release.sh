#!/usr/bin/env bash
# Tests tools/release.sh in temporary folders with stand-in files: the
# version and CHANGELOG checks, the packaging (names, zip contents, the
# exes' version strings, SHA256SUMS) and the "latest" flags. Then runs
# `check` on the real repository (and `package` on real exes when
# RZ_RELEASE_EXE_DIR is set). CI runs it.
set -euo pipefail
unset CDPATH

here=$(cd "$(dirname "$0")" && pwd)
script="$here/release.sh"
repo=$(cd "$here/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fails=0

pass() { echo "ok   $1"; }
fail() { echo "FAIL $1"; fails=$((fails + 1)); }

# A stand-in repository with VERSION in Cargo.toml and CHANGELOG text $2.
setup() {
    rm -rf "$tmp/repo" && mkdir -p "$tmp/repo"
    cat > "$tmp/repo/Cargo.toml" <<EOF
[workspace]
members = []

[workspace.package]
version = "$1"
edition = "2021"

[workspace.dependencies]
version = "9.9.9"
EOF
    printf '%s' "$2" > "$tmp/repo/CHANGELOG.md"
    echo licence > "$tmp/repo/LICENSE"
    echo readme > "$tmp/repo/README.md"
}

# A stand-in exe whose version resource has a FileVersion string $2 and a
# ProductVersion string $3 (default: $2; "-": no such string), laid out as
# String structures like windres writes them, in a 64-bit PE image with one
# section. Its load configuration is $4: "SIZE:FLAGS", the structure's
# length and its DependentLoadFlags (default 320:0x800, as the real exes
# have), or "-" for an image without one.
fake_exe() {
    python3 -I - "$1" "$2" "${3:-$2}" "${4:-320:0x800}" <<'PY'
import struct, sys
path, file_version, product_version, load_config = sys.argv[1:]
def entry(key, value):
    k = (key + "\0").encode("utf-16-le")
    k += b"\0" * (-(len(k) + 6) % 4)
    v = (value + "\0").encode("utf-16-le")
    body = struct.pack("<HHH", 6 + len(k) + len(v), len(value) + 1, 1) + k + v
    return body + b"\0" * (-len(body) % 4)
body = entry("FileVersion", file_version)
if product_version != "-":
    body += entry("ProductVersion", product_version)
body += path.encode()
config = b""
if load_config != "-":
    size, flags = (int(x, 0) for x in load_config.split(":"))
    config = bytearray(size)
    struct.pack_into("<I", config, 0, size)
    struct.pack_into("<H", config, 78, flags)
# DOS header, PE signature, COFF header, PE32+ optional header with 16 data
# directories (the load configuration is the 11th), one section header.
pe, optional_size, rva = 0x40, 240, 0x1000
raw = pe + 24 + optional_size + 40
dos = b"MZ" + b"\0" * 58 + struct.pack("<I", pe)
coff = struct.pack("<HHIIIHH", 0x8664, 1, 0, 0, 0, optional_size, 0x22)
optional = bytearray(optional_size)
struct.pack_into("<H", optional, 0, 0x20B)
struct.pack_into("<I", optional, 108, 16)
if config:
    struct.pack_into("<II", optional, 112 + 10 * 8, rva, len(config))
length = len(config) + len(body)
section = struct.pack("<8sIIII16x", b".rdata", length, rva, length, raw)
with open(path, "wb") as f:
    f.write(dos + b"PE\0\0" + coff + bytes(optional) + section + bytes(config) + body)
PY
}

# expect_ok NAME CMD...: CMD succeeds; its stdout is in $out.
expect_ok() {
    local name=$1; shift
    if out=$(cd "$tmp/repo" && "$@" 2> "$tmp/err"); then pass "$name"; else fail "$name: $(cat "$tmp/err")"; fi
}
# expect_err NAME PATTERN CMD...: CMD fails with PATTERN on stderr.
expect_err() {
    local name=$1 pattern=$2; shift 2
    if (cd "$tmp/repo" && "$@") > /dev/null 2> "$tmp/err"; then
        fail "$name: succeeded"
    elif grep -q -- "$pattern" "$tmp/err"; then
        pass "$name"
    else
        fail "$name: wrong error: $(cat "$tmp/err")"
    fi
}

log='# Changelog

## [Unreleased]

- Not yet.

## [1.2.3] - 2026-01-02

### Added

- One.
- Two.

## [1.2.2] - 2025-12-01

- Old.

[1.2.3]: https://example.invalid/
'

setup 1.2.3 "$log"
expect_ok "check without a tag" bash "$script" check
[ "$out" = $'version=1.2.3\ntag=v1.2.3\nprerelease=false' ] && pass "check output" || fail "check output: $out"
expect_ok "check with the matching tag" bash "$script" check v1.2.3 "$tmp/notes.md"
[ "$(cat "$tmp/notes.md")" = $'### Added\n\n- One.\n- Two.' ] && pass "release notes" || fail "release notes: $(cat "$tmp/notes.md")"
expect_err "tag mismatch" "does not match" bash "$script" check v1.2.4
expect_err "tag without v" "does not match" bash "$script" check 1.2.3

setup 1.2.4 "$log"
expect_err "no CHANGELOG section" 'no (or an empty) "## \[1.2.4\]"' bash "$script" check v1.2.4
setup 1.2.4 $'## [1.2.4]\n\n## [1.2.3]\n\n- x\n'
expect_err "empty CHANGELOG section" "empty" bash "$script" check
setup 1.2 "$log"
expect_err "version not X.Y.Z" "is not X.Y.Z" bash "$script" check
setup 1.2.3+build.1 "$log"
expect_err "build metadata" "is not X.Y.Z" bash "$script" check

setup 2.0.0-pre.1 $'## [2.0.0-pre.1] - 2026-03-04\n\n- Pre.\n'
expect_ok "pre-release check" bash "$script" check v2.0.0-pre.1
[ "$out" = $'version=2.0.0-pre.1\ntag=v2.0.0-pre.1\nprerelease=true' ] && pass "pre-release output" || fail "pre-release output: $out"

# Semantic versioning: hyphens inside pre-release identifiers, no leading
# zeros in numbers or numeric identifiers.
for v in 0.1.0-beta-test.1 0.1.0-0a 0.1.0--.x 1.0.0-rc.0 10.20.30-x-y.7; do
    setup "$v" "## [$v]"$'\n\n- Text.\n'
    expect_ok "valid version $v" bash "$script" check "v$v"
done
for v in 0.1.0-01 0.1.0-beta.01 01.0.0 0.01.0 0.1.0- 0.1.0-a..b 0.1.0-a. 0.1.0-beta_1 0.1.0-beta+1; do
    setup "$v" "## [$v]"$'\n\n- Text.\n'
    expect_err "invalid version $v" "is not X.Y.Z" bash "$script" check
done

# CRLF files and whitespace-only sections.
setup 1.2.3 $'## [1.2.3] - 2026-01-02\r\n\r\n## [1.2.2]\r\n\r\n- x\r\n'
expect_err "empty CHANGELOG section, CRLF" "empty" bash "$script" check
setup 1.2.3 $'## [1.2.3]\n\n  \n\t\n \t \n## [1.2.2]\n\n- x\n'
expect_err "CHANGELOG section of spaces and tabs" "empty" bash "$script" check
setup 1.2.3 $'## [1.2.3] - 2026-01-02\r\n \r\n\t\r\n[1.2.3]: https://example.invalid/\r\n'
expect_err "whitespace-only CHANGELOG section, CRLF" "empty" bash "$script" check
setup 1.2.3 $'## [1.2.3]\r\n\r\n- One.\r\n\r\n- Two.\r\n  \r\n## [1.2.2]\r\n'
expect_ok "undated CHANGELOG heading, CRLF" bash "$script" check v1.2.3 "$tmp/notes.md"
[ "$(cat "$tmp/notes.md")" = $'- One.\n\n- Two.' ] && pass "release notes from CRLF, trimmed" || fail "release notes from CRLF: $(od -c "$tmp/notes.md")"
setup 1.2.3 "$log"
sed -i 's/$/\r/' "$tmp/repo/Cargo.toml"
expect_ok "CRLF Cargo.toml" bash "$script" check v1.2.3
[ "${out%%$'\n'*}" = "version=1.2.3" ] && pass "CRLF Cargo.toml version" || fail "CRLF Cargo.toml version: $out"

# Which release becomes "latest".
flags() {
    local name=$1 want=$2 got=''; shift 2
    if got=$(bash "$script" release-flags "$@" 2> "$tmp/err") && [ "$got" = "$want" ]; then
        pass "$name"
    else
        fail "$name: got '$got' $(cat "$tmp/err")"
    fi
}
flags "first release is latest" "--latest" 0.1.0
flags "first release, empty latest tag" "--latest" 0.1.0 ""
flags "newer than latest" "--latest" 0.2.0 v0.1.0
flags "older than latest" "--latest=false" 0.1.1 v0.2.0
flags "same as latest" "--latest=false" 0.2.0 v0.2.0
flags "numbers compared as numbers" "--latest" 0.10.0 v0.9.0
flags "numbers compared as numbers (older)" "--latest=false" 0.9.9 v0.10.0
flags "major beats minor" "--latest" 2.0.0 v1.99.99
flags "long numbers" "--latest" 0.0.100000000000000000001 v0.0.99999999999999999999
flags "release beats its pre-release" "--latest" 1.0.0 v1.0.0-rc.1
flags "older than a later pre-release" "--latest=false" 1.0.0 v1.0.1-rc.1
flags "pre-release is never latest" "--prerelease --latest=false" 3.0.0-pre.1 v0.1.0
flags "pre-release, no latest yet" "--prerelease --latest=false" 0.1.0-pre.1
expect_err "latest tag without v" "is not vX.Y.Z" bash "$script" release-flags 0.2.0 0.1.0
expect_err "latest tag not a version" "is not vX.Y.Z" bash "$script" release-flags 0.2.0 vfoo
expect_err "release-flags with a bad version" "not a semantic version" bash "$script" release-flags 0.2

# Packaging.
setup 1.2.3 "$log"
mkdir -p "$tmp/exe"
fake_exe "$tmp/exe/rztray.exe" 1.2.3
fake_exe "$tmp/exe/rzctl.exe" 1.2.3
expect_ok "package" bash "$script" package "$tmp/exe" "$tmp/out"
# Byte order, whatever the locale: en_US sorts SHA256SUMS after the exes.
names=$(cd "$tmp/out" && ls | LC_ALL=C sort | tr '\n' ' ')
[ "$names" = "SHA256SUMS rzctl.exe rztray-1.2.3-windows-x64.zip rztray.exe " ] && pass "asset names" || fail "asset names: $names"
listing=$(python3 -I -c 'import sys, zipfile; print(" ".join(sorted(zipfile.ZipFile(sys.argv[1]).namelist())))' "$tmp/out/rztray-1.2.3-windows-x64.zip")
[ "$listing" = "LICENSE README.md rzctl.exe rztray.exe" ] && pass "zip contents" || fail "zip contents: $listing"
if (cd "$tmp/out" && sha256sum -c --strict SHA256SUMS > /dev/null); then pass "sums verify"; else fail "sums verify"; fi
if grep -qvE '^[0-9a-f]{64}  (rztray\.exe|rzctl\.exe|rztray-1\.2\.3-windows-x64\.zip)$' "$tmp/out/SHA256SUMS" ||
    [ "$(wc -l < "$tmp/out/SHA256SUMS")" -ne 3 ] || grep -q $'\r' "$tmp/out/SHA256SUMS"; then
    fail "SHA256SUMS format: $(cat "$tmp/out/SHA256SUMS")"
else
    pass "SHA256SUMS format"
fi
expect_err "output not empty" "is not empty" bash "$script" package "$tmp/exe" "$tmp/out"
# An exported CDPATH must not send package's `cd OUT_DIR` into another folder.
mkdir -p "$tmp/decoy/rel-out"
(cd "$tmp/repo" && CDPATH="$tmp/decoy" bash "$script" package "$tmp/exe" rel-out > /dev/null 2> "$tmp/err") &&
    [ -f "$tmp/repo/rel-out/SHA256SUMS" ] && [ -z "$(ls -A "$tmp/decoy/rel-out")" ] &&
    pass "package with CDPATH set" || fail "package with CDPATH set: $(cat "$tmp/err")"
fake_exe "$tmp/exe/rzctl.exe" 1.2.2
expect_err "exe version mismatch" "rzctl.exe: FileVersion is '1.2.2', not '1.2.3'" bash "$script" package "$tmp/exe" "$tmp/out2"
# The expected version as part of a longer one, or a key missing.
setup 0.1.0 $'## [0.1.0]\n\n- x\n'
fake_exe "$tmp/exe/rzctl.exe" 0.1.0
fake_exe "$tmp/exe/rztray.exe" 10.1.0
expect_err "exe version 10.1.0 for 0.1.0" "rztray.exe: FileVersion is '10.1.0'" bash "$script" package "$tmp/exe" "$tmp/out2"
fake_exe "$tmp/exe/rztray.exe" 0.1.0-beta.1
expect_err "exe version 0.1.0-beta.1 for 0.1.0" "rztray.exe: FileVersion is '0.1.0-beta.1'" bash "$script" package "$tmp/exe" "$tmp/out2"
fake_exe "$tmp/exe/rztray.exe" 0.1.0 10.1.0
expect_err "exe ProductVersion 10.1.0 for 0.1.0" "rztray.exe: ProductVersion is '10.1.0'" bash "$script" package "$tmp/exe" "$tmp/out2"
fake_exe "$tmp/exe/rztray.exe" 0.1.0 -
expect_err "exe without ProductVersion" "rztray.exe: no ProductVersion" bash "$script" package "$tmp/exe" "$tmp/out2"
[ ! -e "$tmp/out2" ] && pass "nothing packaged on a version error" || fail "nothing packaged on a version error"
setup 0.1.0-beta.1 $'## [0.1.0-beta.1]\n\n- x\n'
fake_exe "$tmp/exe/rztray.exe" 0.1.0-beta.1
fake_exe "$tmp/exe/rzctl.exe" 0.1.0
expect_err "exe version 0.1.0 for 0.1.0-beta.1" "rzctl.exe: FileVersion is '0.1.0'" bash "$script" package "$tmp/exe" "$tmp/out2"
fake_exe "$tmp/exe/rzctl.exe" 0.1.0-beta.1
expect_ok "package a pre-release" bash "$script" package "$tmp/exe" "$tmp/out4"
[ -f "$tmp/out4/rztray-0.1.0-beta.1-windows-x64.zip" ] && pass "pre-release zip name" || fail "pre-release zip name: $(ls "$tmp/out4")"
# The exes must ask Windows for their imported DLLs from System32 only: the
# load configuration an old linker leaves out.
setup 0.1.0-beta.1 $'## [0.1.0-beta.1]\n\n- x\n'
for bad in - 320:0 320:0x1000 112:0x800 147:0x800; do
    fake_exe "$tmp/exe/rztray.exe" 0.1.0-beta.1 0.1.0-beta.1 "$bad"
    expect_err "exe with load configuration $bad" "rztray.exe: no load configuration" bash "$script" package "$tmp/exe" "$tmp/out6"
done
fake_exe "$tmp/exe/rztray.exe" 0.1.0-beta.1
fake_exe "$tmp/exe/rzctl.exe" 0.1.0-beta.1 0.1.0-beta.1 -
expect_err "rzctl.exe without a load configuration" "rzctl.exe: no load configuration" bash "$script" package "$tmp/exe" "$tmp/out6"
fake_exe "$tmp/exe/rzctl.exe" 0.1.0-beta.1 0.1.0-beta.1 148:0x800
expect_ok "a load configuration of 148 bytes" bash "$script" package "$tmp/exe" "$tmp/out6"
printf 'MZ' > "$tmp/exe/rzctl.exe"
expect_err "an exe that is no PE image" "rzctl.exe: no" bash "$script" package "$tmp/exe" "$tmp/out7"
[ ! -e "$tmp/out7" ] && pass "nothing packaged without the load configuration" || fail "nothing packaged without the load configuration"
fake_exe "$tmp/exe/rzctl.exe" 0.1.0-beta.1
# package checks the version itself: it goes into the zip's name.
for v in 1.2 1.2.3+build.1 '1.2.3/../x' '1.2.3 x'; do
    setup "$v" "## [$v]"$'\n\n- x\n'
    expect_err "package refuses version $v" "is not X.Y.Z" bash "$script" package "$tmp/exe" "$tmp/out5"
done
[ ! -e "$tmp/out5" ] && pass "nothing packaged for a bad version" || fail "nothing packaged for a bad version"
setup 0.1.0-beta.1 $'## [0.1.0-beta.1]\n\n- x\n'
rm "$tmp/exe/rzctl.exe"
expect_err "missing exe" "missing" bash "$script" package "$tmp/exe" "$tmp/out3"

# The real repository: its version has a CHANGELOG section.
if (cd "$repo" && bash "$script" check > /dev/null 2> "$tmp/err"); then
    pass "this repository's version and CHANGELOG"
else
    fail "this repository: $(cat "$tmp/err")"
fi

# Exes from a real build, when RZ_RELEASE_EXE_DIR names their folder (e.g.
# the release dir that tools/build.sh prints): their version resource holds
# this repository's version.
if [ -n "${RZ_RELEASE_EXE_DIR:-}" ]; then
    if (cd "$repo" && bash "$script" package "$RZ_RELEASE_EXE_DIR" "$tmp/real" > /dev/null 2> "$tmp/err"); then
        pass "real exes in $RZ_RELEASE_EXE_DIR"
    else
        fail "real exes: $(cat "$tmp/err")"
    fi
fi

if [ "$fails" -ne 0 ]; then
    echo "$fails test(s) failed"
    exit 1
fi
echo "all release script tests passed"
