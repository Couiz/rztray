#!/usr/bin/env bash
# Exercise the runner with stand-in commands, without builds or network access.
set -euo pipefail
unset CDPATH
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/tools" "$tmp/bin"
cp "$here/ci.sh" "$here/git.sh" "$here/target-dir.sh" "$tmp/tools/"
cat > "$tmp/bin/cargo" <<'EOF'
#!/usr/bin/env bash
echo "cargo $*"
if [ "${STUB_FAIL:-}" = "$1" ]; then exit 1; fi
EOF
cat > "$tmp/bin/git" <<'EOF'
#!/usr/bin/env bash
shift 2
case $1 in
    status) echo -n "${STUB_DIRTY:-}" ;;
    remote) echo https://github.com/example/project.git ;;
    rev-parse) echo 0123456789012345678901234567890123456789 ;;
esac
EOF
cat > "$tmp/bin/gh" <<'EOF'
#!/usr/bin/env bash
if [[ $* == *POST* ]]; then echo 'unexpected POST' >&2; exit 99; fi
if [ "${STUB_REMOTE:-1}" = 0 ]; then exit 1; fi
echo 0123456789012345678901234567890123456789
EOF
cat > "$tmp/bin/hostname" <<'EOF'
#!/usr/bin/env bash
echo stub-host-name
EOF
cp "$tmp/bin/cargo" "$tmp/bin/cargo-deny"
chmod +x "$tmp/bin/"*
export PATH="$tmp/bin:$PATH" CARGO_TARGET_DIR="$tmp/target" TMPDIR="$tmp"
check() {
    local want=$1 pattern=$2 rc=0
    shift 2
    bash "$tmp/tools/ci.sh" "$@" > "$tmp/output" 2>&1 || rc=$?
    if [ "$rc" != "$want" ] || ! grep -qE "$pattern" "$tmp/output"; then
        cat "$tmp/output"; echo "FAIL: expected $want / $pattern, got $rc"; exit 1
    fi
    echo "ok   ci: $* ($want)"
}
check 2 'unknown option' --bogus
check 2 'unknown step' --only missing
check 2 'empty step' --skip fmt,
check 0 '^demo-test$' --list
# An exported CDPATH must not send the script's cd into another folder.
mkdir -p "$tmp/decoy/tools"
[ "$(cd "$tmp" && CDPATH="$tmp/decoy" bash tools/ci.sh --list)" = "$(bash "$tmp/tools/ci.sh" --list)" ]
echo 'ok   ci: relative path with CDPATH set'
mkdir -p "$tmp/target-demo/ci.keep" "$tmp/target-demo/ci.123456789" "$tmp/target-demo/other"
echo sentinel > "$tmp/target-demo/ci.filetest"
touch -d '30 days ago' "$tmp/target-demo/ci.filetest"
for n in {1..7}; do
    mkdir "$tmp/target-demo/ci.0000000$n"
    touch -d "$n days ago" "$tmp/target-demo/ci.0000000$n"
done
check 0 'partial=1' --only fmt
[ -f "$tmp/target-demo/ci.filetest" ]
[ "$(find "$tmp/target-demo" -maxdepth 1 -type d -name 'ci.????????' | wc -l)" = 5 ]
[ -d "$tmp/target-demo/ci.00000001" ]; [ -d "$tmp/target-demo/ci.00000004" ]
[ ! -e "$tmp/target-demo/ci.00000005" ]
[ -d "$tmp/target-demo/ci.keep" ]; [ -d "$tmp/target-demo/ci.123456789" ]; [ -d "$tmp/target-demo/other" ]
export STUB_FAIL=fmt
check 1 'fmt +FAIL' --only fmt
check 1 'clippy +ok' --skip deny
check 1 'clippy +skipped' --fail-fast
unset STUB_FAIL
check 2 'complete run' --status --only fmt
export STUB_DIRTY='?? untracked'
check 2 'clean tree' --status
unset STUB_DIRTY
export STUB_REMOTE=0
check 2 'HEAD is not accessible' --status
unset STUB_REMOTE
check 0 'gh api --method POST repos/example/project/statuses/0123456789012345678901234567890123456789 -f context=ci/local -f state=success -f description=[0-9]+/[0-9]+\\ steps\\ passed\\ in\\ [0-9]+m[0-9]+s $' --status-dry-run
# The status is public: it must not name the machine that ran the checks.
if grep -q stub-host-name "$tmp/output"; then echo 'FAIL: host name in the status request'; exit 1; fi
