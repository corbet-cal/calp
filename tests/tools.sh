#!/usr/bin/env bash
# SPDX-License-Identifier: LGPL-3.0-only WITH LGPL-3.0-linking-exception
# Offline test of tools/calp-drift and tools/calp-apply with stub stalwart-cli and calp on PATH.
# Usage: tests/tools.sh <path to tools/calp-drift> <path to tools/calp-apply>
set -euo pipefail
drift=$1
apply=$2
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/bin"
cat > "$work/bin/stalwart-cli" <<'S'
case "$1" in
  describe)
    [ -z "${STUB_DESCRIBE_FAIL:-}" ] || exit 1
    printf '%s\n' 'Account   An account.' 'CalendarScheduling   Scheduling.' 'Domain   A domain.' 'Role   A role.' 'SystemSettings   Settings.' 'Tenant   A tenant.' 'VideoProvider   New.' '' ;;
  snapshot)
    echo "$@" > "$STUB_DIR/snapshot-args"
    echo "$STALWART_USER:$STALWART_PASSWORD:$STALWART_URL" > "$STUB_DIR/cli-env"
    : > "$STUB_DIR/snap.ndjson"
    [ -z "${STUB_SNAPSHOT_FAIL:-}" ] ;;
  apply)
    echo "$@" > "$STUB_DIR/apply-args"
    cat > "$STUB_DIR/applied.ndjson"
    exit "${STUB_APPLY_RC:-0}" ;;
  create)
    echo "$@" >> "$STUB_DIR/create-args"
    exit "${STUB_CREATE_RC:-0}" ;;
esac
S
cat > "$work/bin/calp" <<'S'
echo "$@" >> "$STUB_DIR/calp-args"
case "$1" in
  drift) exit "${STUB_CALP_RC:-0}" ;;
  apply) [ -z "${STUB_CALP_LINES:-}" ] || echo "$STUB_CALP_LINES"; exit "${STUB_CALP_RC:-0}" ;;
esac
S
# the shebang names the bash running this test (the sandbox has no /bin/bash or /usr/bin/env)
for f in "$work/bin/"*; do { echo "#!$BASH"; cat "$f"; } > "$f.new"; mv "$f.new" "$f"; done
chmod +x "$work/bin/"*

export PATH="$work/bin:$PATH" STUB_DIR="$work" HOME="$work"
export CALP_DECLARATION="$work/calendar.json" CALP_CA=/dev/null CALP_SNAPSHOT="$work/snap.ndjson" CALP_LINES="$work/lines.ndjson"
export STALWART_URL=https://stalwart.invalid:8443 STALWART_RECOVERY_ADMIN=admin:p:a:ss
fail() { echo "FAIL: $*" >&2; cat "$work/out" >&2 2>/dev/null; exit 1; }
run() { set +e; bash "$1" >"$work/out" 2>&1; rc=$?; set -e; }
reset() { rm -f "$work"/create-args "$work"/calp-args "$work"/apply-args "$work"/applied.ndjson "$work"/lines.ndjson; }

# calp-drift
reset
run "$drift"; [ "$rc" = 0 ] || fail "clean drift rc=$rc"
grep -q "calp-drift: no drift" "$work/out" || fail "no-drift line"
grep -q -- "--output $work/snap.ndjson CalendarScheduling SystemSettings Role Domain" "$work/snapshot-args" || fail "types: $(cat "$work/snapshot-args")"
grep -q -- "--allow-unresolved Account,Tenant,VideoProvider " "$work/snapshot-args" || fail "allow-unresolved: every type of the server that is not selected"
STUB_DESCRIBE_FAIL=1 run "$drift"; [ "$rc" = 2 ] || fail "type list failure rc=$rc"
CALP_UNRESOLVED=Only run "$drift"; grep -q -- "--allow-unresolved Only " "$work/snapshot-args" || fail "override"
reset; run "$drift"
[ "$(cat "$work/cli-env")" = "admin:p:a:ss:https://stalwart.invalid:8443" ] || fail "credential split"
[ "$(cat "$work/calp-args")" = "drift $work/calendar.json $work/snap.ndjson" ] || fail "calp args: $(cat "$work/calp-args")"
grep -q "p:a:ss" "$work/out" && fail "credential leaked to output"
STUB_CALP_RC=1 run "$drift"; [ "$rc" = 1 ] || fail "drift rc=$rc"; grep -q "DRIFT" "$work/out" || fail "drift message"
STUB_CALP_RC=2 run "$drift"; [ "$rc" = 2 ] || fail "error rc=$rc"; grep -q "error (calp exit 2)" "$work/out" || fail "error message"
STUB_SNAPSHOT_FAIL=1 run "$drift"; [ "$rc" = 2 ] || fail "snapshot failure rc=$rc"
(unset STALWART_URL; run "$drift"; [ "$rc" != 0 ]) || fail "missing URL must fail"
(unset STALWART_RECOVERY_ADMIN; run "$drift"; [ "$rc" != 0 ]) || fail "missing credential must fail"

# calp-apply: nothing to change, the CLI is not called
reset
run "$apply"; [ "$rc" = 0 ] || fail "nothing rc=$rc"
grep -q "calp-apply: nothing to change" "$work/out" || fail "nothing message"
[ ! -e "$work/apply-args" ] || fail "the CLI applied an empty plan"
[ "$(cat "$work/calp-args")" = "apply $work/calendar.json $work/snap.ndjson" ] || fail "calp apply args: $(cat "$work/calp-args")"

# calp-apply: lines are handed to the CLI on standard input
reset
STUB_CALP_LINES='{"@type":"update","object":"CalendarScheduling","value":{"maxRecipients":50}}' run "$apply"; [ "$rc" = 0 ] || fail "apply rc=$rc"
[ "$(cat "$work/apply-args")" = "apply --stdin" ] || fail "apply args: $(cat "$work/apply-args")"
grep -q maxRecipients "$work/applied.ndjson" || fail "lines did not reach the CLI"
grep -q "calp-apply: applied" "$work/out" || fail "applied message"
grep -q "p:a:ss" "$work/out" && fail "credential leaked to output"
[ ! -e "$work/create-args" ] || fail "settings were reloaded for a plan that did not touch SystemSettings"

# a plan that touched SystemSettings: the settings are reloaded, after the apply
reset
STUB_CALP_LINES='{"@type":"update","object":"SystemSettings","value":{"services":{}}}' run "$apply"; [ "$rc" = 0 ] || fail "settings rc=$rc"
[ "$(cat "$work/create-args")" = "create Action/ReloadSettings --json {}" ] || fail "reload args: $(cat "$work/create-args" 2>/dev/null)"
grep -q "settings reloaded" "$work/out" || fail "reload message"
# a refused reload is the Job's failure, and says the plan is in place
STUB_CREATE_RC=1 STUB_CALP_LINES='{"@type":"update","object":"SystemSettings","value":{}}' run "$apply"; [ "$rc" = 1 ] || fail "refused reload rc=$rc"
grep -q "ReloadSettings was refused" "$work/out" || fail "refused reload message"
# an apply the CLI refuses never reaches the reload
reset
STUB_APPLY_RC=3 STUB_CALP_LINES='{"@type":"update","object":"SystemSettings","value":{}}' run "$apply"; [ "$rc" = 3 ] || fail "cli failure before reload rc=$rc"
[ ! -e "$work/create-args" ] || fail "reload ran after a failed apply"

# dry run: the CLI only validates
reset
CALP_APPLY_DRY_RUN=1 STUB_CALP_LINES='{"@type":"update","object":"SystemSettings","value":{}}' run "$apply"; [ "$rc" = 0 ] || fail "dry rc=$rc"
[ "$(cat "$work/apply-args")" = "apply --stdin --dry-run" ] || fail "dry args: $(cat "$work/apply-args")"
[ ! -e "$work/create-args" ] || fail "a dry run reloaded the settings"
grep -q "dry run, validated only" "$work/out" || fail "dry message"

# calp refuses: nothing reaches the CLI, calp's code is the exit code
reset
STUB_CALP_RC=2 STUB_CALP_LINES='{"x":1}' run "$apply"; [ "$rc" = 2 ] || fail "refusal rc=$rc"
[ ! -e "$work/apply-args" ] || fail "a refused plan was applied"
grep -q "calp refused" "$work/out" || fail "refusal message"

# the CLI fails: its failure is the Job's failure
reset
STUB_APPLY_RC=3 STUB_CALP_LINES='{"x":1}' run "$apply"; [ "$rc" = 3 ] || fail "cli failure rc=$rc"
STUB_SNAPSHOT_FAIL=1 run "$apply"; [ "$rc" = 2 ] || fail "snapshot failure rc=$rc"
(unset STALWART_RECOVERY_ADMIN; run "$apply"; [ "$rc" != 0 ]) || fail "missing credential must fail"
echo "calp tools: all cases passed"
