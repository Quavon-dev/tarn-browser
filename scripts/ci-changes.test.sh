#!/usr/bin/env bash
# SPDX-FileCopyrightText: The Tarn contributors
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
script="$(cd "$(dirname "$0")" && pwd)/ci-changes.sh"
status=0
expect() {
  local want="$1" got
  shift
  got="$(printf '%s\n' "$@" | "$script" --classify | grep '=true' | cut -d= -f1 | paste -sd' ' - || true)"
  [[ "$got" == "$want" ]] || { echo "ci-changes: $* -> '$got', expected '$want'" >&2; status=1; }
}
expect "" README.md docs/release.md mobile/evidence/a.png .github/ISSUE_TEMPLATE/bug.yml
expect "" ""
expect "code shared desktop mobile linux" docs/themes.md
expect "code" docs/vex.json
expect "code shared desktop mobile linux" crates/app/src/lib.rs README.md
expect "code shared desktop nsh mobile linux" .github/workflows/ci.yml
expect "code" .github/workflows/ci-retry.yml .github/zizmor.yml
expect "code desktop" .github/cargo-tests.toml
expect "code" .github/workflows/release.yml
expect "code shared desktop mobile linux" .github/workflows/nightly.yml scripts/appcast.sh
expect "code shared desktop mobile linux" Cargo.lock
engine="$(! grep -qx release=current "${script%/*}/../packaging/apps.conf" || echo " engine-update")"
expect "code shared desktop mobile linux$engine" packaging/cef.lock Cargo.lock
expect "code shared desktop mobile linux" mobile/app/assets/brand/icon.png crates/store/src/lib.rs
expect "code desktop" desktop/src/lib.rs vendor/rune/Cargo.toml
expect "code shared desktop mobile linux" desktop/src/lib.rs vendor/gpui/Cargo.toml
expect "code shared desktop mobile linux" crates/app/tests/lockdown.rs
expect "code linux" linux/src/main.rs linux/README.md
expect "code mobile" mobile/app/src/lib.rs
expect "code mobile" mobile/app/assets/brand/icon.png
expect "code nsh" nsh-shared/src/theme.rs
[[ "$(EVENT=workflow_dispatch "$script" | grep -c '=true')" == 6 ]] || { echo "ci-changes: manual runs must run every job" >&2; status=1; }
for event in push workflow_dispatch schedule; do
  [[ "$(EVENT=$event "$script" | grep -c '=true')" == 6 ]] || { echo "ci-changes: $event must run every job" >&2; status=1; }
done
repo="$(mktemp -d)"
trap 'rm -rf "$repo" "${fake:-}"' EXIT
commit() { git -C "$repo" -c commit.gpgsign=false -c user.name=t -c user.email=t@t commit -qm "$1"; }
count_on() { awk -F= '/=(true|false)$/ { n++ } $2 == "true" { on++ } END { print (n >= 6 ? on + 0 : "no answer") }'; }
in_repo() { (cd "$repo" && env "$@" "$script" | count_on) || true; }
git -C "$repo" init -q
mkdir -p "$repo/crates/x" && seq 1 50 > "$repo/crates/x/sec.rs" && git -C "$repo" add . && commit a
mkdir "$repo/docs" && git -C "$repo" mv crates/x/sec.rs docs/sec.rs && commit b
[[ "$(in_repo EVENT=pull_request)" == 5 ]] || { echo "ci-changes: moving code into docs/ must still run every job" >&2; status=1; }
[[ "$(in_repo EVENT=merge_group)" == 5 ]] || { echo "ci-changes: a queue entry moving code into docs/ must still run every job" >&2; status=1; }
echo note > "$repo/docs/note.md" && git -C "$repo" add . && commit c
[[ "$(in_repo EVENT=merge_group)" == 0 ]] || { echo "ci-changes: a merge queue entry that changes only docs must skip the builds" >&2; status=1; }
[[ "$(in_repo EVENT=merge_group BASE="$(git -C "$repo" rev-list --max-parents=0 HEAD)")" == 5 ]] \
  || { echo "ci-changes: a merge queue entry must count every change since main" >&2; status=1; }
[[ "$(cd "$repo" && EVENT=pull_request BASE=missing "$script" 2>/dev/null | grep -c '=true')" == 7 ]] || { echo "ci-changes: an unreadable change must run every job, today's apps included" >&2; status=1; }
# A push reuses a pull request's CI only for the exact tree that passed; anything else runs every job.
fake="$(mktemp -d)"
cat > "$fake/gh" <<'GH'
#!/usr/bin/env bash
[[ "${FAKE_FAIL:-}" == 1 ]] && exit 1
case "$2" in
  */commits/*/pulls) echo "${FAKE_PR_HEAD:-}" ;;
  */commits/"$SHA") echo tree-main ;;
  */commits/*) echo "${FAKE_HEAD_TREE:-tree-main}" ;;
  *event=merge_group) echo "${FAKE_QUEUE_RUN:-}" ;;
  */compare/*...*) base="${2##*/}" && git rev-list --count "${base#*...}..${base%...*}" ;;
  *"/ci.yml/runs?head_sha=${FAKE_PR_HEAD:-none}&event=pull_request")
    read -r state result <<<"${FAKE_RUN:-completed success}"
    jq -n --arg s "$state" --arg c "$result" --arg t "${FAKE_TITLE:-[main] fix: x}" \
      '{workflow_runs: (if $s == "none" then [] else [{created_at: "2", status: $s, conclusion: $c, display_title: $t}, {created_at: "1", status: "completed", conclusion: "success", display_title: "[main] x"}] end)}' | jq -r "$4" ;;
  *) exit 1 ;;
esac
GH
chmod +x "$fake/gh"
push() { env PATH="$fake:$PATH" EVENT=push GH_REPO=o/r SHA=0123456789012345678901234567890123456789 "$@" "$script" 2>/dev/null | count_on || true; }
[[ "$(push FAKE_PR_HEAD=abc)" == 0 ]] || { echo "ci-changes: a push of a passed pull request's exact tree must skip" >&2; status=1; }
[[ "$(push FAKE_PR_HEAD=abc FAKE_RUN='completed failure')" == 6 ]] || { echo "ci-changes: a failed pull request run must not be reused" >&2; status=1; }
[[ "$(push FAKE_PR_HEAD=abc FAKE_RUN='in_progress null')" == 6 ]] || { echo "ci-changes: an unfinished pull request run must not be reused" >&2; status=1; }
[[ "$(push FAKE_PR_HEAD=abc FAKE_HEAD_TREE=tree-other)" == 6 ]] || { echo "ci-changes: another tree must run every job" >&2; status=1; }
[[ "$(push FAKE_PR_HEAD=abc FAKE_TITLE='[other] x')" == 6 ]] || { echo "ci-changes: a run into another branch must not be reused" >&2; status=1; }
[[ "$(push FAKE_PR_HEAD=)" == 6 ]] || { echo "ci-changes: a push without a merged pull request must run every job" >&2; status=1; }
[[ "$(push FAKE_PR_HEAD=abc FAKE_FAIL=1)" == 6 ]] || { echo "ci-changes: an API error must run every job" >&2; status=1; }
[[ "$(push FAKE_PR_HEAD= FAKE_QUEUE_RUN='completed success')" == 0 ]] || { echo "ci-changes: a push of a commit that passed the merge queue must skip" >&2; status=1; }
[[ "$(push FAKE_PR_HEAD= FAKE_QUEUE_RUN='completed failure')" == 6 ]] || { echo "ci-changes: a failed merge queue run must not be reused" >&2; status=1; }
[[ "$(push FAKE_PR_HEAD= FAKE_QUEUE_RUN='in_progress null')" == 6 ]] || { echo "ci-changes: an unfinished merge queue run must not be reused" >&2; status=1; }
# A merge queue entry reuses its pull request's CI only while main adds nothing to the head that passed;
# its shared change needs every job but nsh-shared.
queue() { (cd "$repo" && env PATH="$fake:$PATH" EVENT=merge_group BASE=main GH_REPO=o/r SHA=queue FAKE_PR_HEAD="$(git rev-parse pr)" "$@" "$script" 2>/dev/null | count_on) || true; }
merge() { git -C "$repo" checkout -q --detach main && git -C "$repo" -c commit.gpgsign=false -c user.name=t -c user.email=t@t merge -q --no-ff -m merge pr; }
git -C "$repo" branch -M main && git -C "$repo" checkout -q -b pr
echo code > "$repo/crates-new.rs" && git -C "$repo" add . && commit d
merge
[[ "$(queue)" == 0 ]] || { echo "ci-changes: a queue entry whose pull request holds all of main and passed must skip" >&2; status=1; }
[[ "$(queue FAKE_RUN='completed failure')" == 5 ]] || { echo "ci-changes: a queue entry must not reuse a failed run" >&2; status=1; }
[[ "$(queue FAKE_RUN='in_progress null')" == 5 ]] || { echo "ci-changes: a queue entry must not reuse an unfinished run" >&2; status=1; }
[[ "$(queue FAKE_RUN=none)" == 5 ]] || { echo "ci-changes: a queue entry must not reuse a missing run" >&2; status=1; }
[[ "$(queue FAKE_TITLE='[other] [main] x')" == 5 ]] || { echo "ci-changes: a queue entry must not reuse a run into another branch" >&2; status=1; }
[[ "$(queue FAKE_PR_HEAD=other)" == 5 ]] || { echo "ci-changes: a queue entry must not reuse another commit's run" >&2; status=1; }
[[ "$(queue FAKE_FAIL=1)" == 5 ]] || { echo "ci-changes: a queue entry must run every job after an API error" >&2; status=1; }
git -C "$repo" checkout -q main && echo more > "$repo/docs/more.md" && git -C "$repo" add . && commit e
merge
[[ "$(queue)" == 5 ]] || { echo "ci-changes: a queue entry that main adds to must run every job" >&2; status=1; }
exit "$status"
