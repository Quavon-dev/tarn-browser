#!/usr/bin/env bash
# SPDX-FileCopyrightText: The Tarn contributors
# SPDX-License-Identifier: GPL-3.0-or-later
# Prints which CI jobs a change needs, as GitHub step outputs (code, shared, desktop, nsh, mobile, linux).
# engine-update is true for a change of the Chromium build while releases ship today's apps.
# With --classify it reads changed paths from stdin; otherwise it diffs a pull request's or merge
# queue entry's merge commit against $BASE, else its first parent. A push skips every job only when
# its commit passed the merge queue, or its tree is exactly the head of a merged pull request whose
# latest CI run was into main and passed (that code was already checked); other pushes, manual and
# scheduled runs and any API error run every job. A merge queue entry skips them for the same reason
# when the head of its pull request, the merge commit's second parent, holds all of main and its
# latest CI run was into main and passed.
set -euo pipefail

all() { printf '%s=true\n' code shared desktop nsh mobile linux; }
none() { printf '%s=false\n' code shared desktop nsh mobile linux; }

pull_request_passed() {
  local result
  result=$(gh api "repos/$GH_REPO/actions/workflows/ci.yml/runs?head_sha=$1&event=pull_request" \
    --jq '.workflow_runs | sort_by(.created_at) | last | "\(.status) \(.conclusion) \(.display_title | startswith("[main] "))"') &&
    [[ "$result" == "completed success true" ]]
}

queue_entry_passed() {
  local main head behind
  main=$(git rev-parse -q --verify 'HEAD^1') && head=$(git rev-parse -q --verify 'HEAD^2') &&
    behind=$(gh api "repos/$GH_REPO/compare/$main...$head" --jq .behind_by) && [[ "$behind" == 0 ]] && pull_request_passed "$head"
}

# Prints $SHA when its latest merge queue run succeeded, else the head SHA of a merged pull request
# whose tree equals $SHA's and whose latest CI run on that head, into main, succeeded; prints nothing otherwise.
tested_head() {
  local tree head result
  result=$(gh api "repos/$GH_REPO/actions/workflows/ci.yml/runs?head_sha=$SHA&event=merge_group" \
    --jq '.workflow_runs | sort_by(.created_at) | last | "\(.status) \(.conclusion)"') &&
    [[ "$result" == "completed success" ]] && { echo "$SHA"; return 0; }
  tree=$(gh api "repos/$GH_REPO/commits/$SHA" --jq .commit.tree.sha) || return 0
  for head in $(gh api "repos/$GH_REPO/commits/$SHA/pulls" --jq '.[] | select(.merged_at != null) | .head.sha'); do
    [[ "$(gh api "repos/$GH_REPO/commits/$head" --jq .commit.tree.sha)" == "$tree" ]] || continue
    pull_request_passed "$head" && { echo "$head"; return 0; }
  done
}

classify() {
  local engine_update=false code=false shared=false desktop=false nsh=false mobile=false linux=false path
  while IFS= read -r path; do
    [[ -n "$path" ]] || continue
    case "$path" in
      # browser-core's tests read docs/themes.md.
      docs/themes.md | docs/vex.json) ;;
      packaging/cef.lock) ! grep -qx release=current "$(dirname "$0")/../packaging/apps.conf" || engine_update=true ;;
      *.md | docs/* | */evidence/* | LICENSE* | .github/ISSUE_TEMPLATE/* | .github/CODEOWNERS | .editorconfig) continue ;;
    esac
    code=true
    case "$path" in
      # Other workflows and GitHub settings run none of the builds; the check job lints them.
      .github/workflows/ci.yml) shared=true nsh=true ;;
      .github/cargo-tests.toml) desktop=true ;;
      .github/* | docs/vex.json) ;;
      # Only the desktop shell and the Flatpak that holds it build these.
      desktop/* | vendor/rune/*) desktop=true ;;
      linux/*) linux=true ;;
      mobile/*) mobile=true ;;
      nsh-shared/*) nsh=true ;;
      *) shared=true ;;
    esac
  done
  $shared && desktop=true && mobile=true && linux=true
  printf 'code=%s\nshared=%s\ndesktop=%s\nnsh=%s\nmobile=%s\nlinux=%s\nengine-update=%s\n' "$code" "$shared" "$desktop" "$nsh" "$mobile" "$linux" "$engine_update"
}

if [[ "${1:-}" == --classify ]]; then
  classify
  exit 0
fi

if [[ "${EVENT:-}" == merge_group && -n "${GH_REPO:-}" ]] && queue_entry_passed; then
  echo "the pull request's head holds all of main and passed CI" >&2
  none
elif [[ "${EVENT:-}" == pull_request || "${EVENT:-}" == merge_group ]] && files="$(git diff --no-renames --name-only "${BASE:-HEAD^1}" HEAD)"; then
  # --no-renames lists a moved file under its old path too, so moving code into docs/ still counts.
  classify <<<"$files"
elif [[ "${EVENT:-}" == push && -n "${GH_REPO:-}" && "${SHA:-}" =~ ^[0-9a-f]{40}$ ]] && head="$(tested_head)" && [[ -n "$head" ]]; then
  echo "$head has this exact tree and passed CI" >&2
  none
else
  all
  # A change that cannot be read may be an engine update.
  [[ "${EVENT:-}" != @(pull_request|merge_group) ]] || echo engine-update=true
fi
