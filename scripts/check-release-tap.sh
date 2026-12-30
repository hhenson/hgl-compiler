#!/usr/bin/env bash
# Checks the release workflow's tap jobs and scripts/release-tap.sh offline.
# Formula checks use the tap's 0.2.13 formulas (scripts/tests/tap).
# For `open` and `bottle`, a stand-in for `gh` answers from canned data and
# records what is sent. Run from the repository's root.
set -euo pipefail

fixtures=$PWD/scripts/tests/tap
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT

# The script reads its environment as it loads.
export GITHUB_REPOSITORY=hhenson/hgl-compiler VERSION=2026.12.18 TAP_REPO=hhenson/homebrew-hgraph \
  RUNNER_TEMP=$scratch GITHUB_SERVER_URL=https://github.com GITHUB_RUN_ID=1 GITHUB_OUTPUT=$scratch/output \
  RELEASE_COMMIT=$(printf c | sha256sum | cut -c1-40) TAP_APP_TOKEN=tap-token
# shellcheck source=release-tap.sh
source scripts/release-tap.sh

ok() { echo "ok: $*"; }
check() { # DESCRIPTION COMMAND...: the command succeeds
  local what=$1
  shift
  "$@" || { echo "FAILED: $what" >&2; exit 1; }
  ok "$what"
}
rejects() { # DESCRIPTION COMMAND...: the command fails, in a subshell, with a message
  local what=$1
  shift
  if ("$@") 2> "$scratch/err"; then echo "FAILED (accepted): $what" >&2; exit 1; fi
  grep -q '^::error::' "$scratch/err" || { echo "FAILED (no message): $what" >&2; exit 1; }
  ok "$what"
}

# On a reuse hit, publish succeeds with the bundle and verify jobs skipped.
# Both jobs need a status function to avoid Actions' implicit success() (#1939).
tap_gate() {
  awk -v job="$1:" '
    /^  [^ ]/ { selected = ($1 == job) }
    selected && /^    (needs|if): / { print }
  ' .github/workflows/release.yml
}
# Apple diff cannot read Bash's process substitution via /dev/fd.
tap_gate tap > "$scratch/tap.yml"
check 'reuse: successful publication reaches the tap' diff -u - "$scratch/tap.yml" <<'YAML'
    needs: [reuse-build, publish]
    if: ${{ !cancelled() && needs.publish.result == 'success' }}
YAML
tap_gate tap-bottle > "$scratch/tap-bottle.yml"
check 'reuse: an open tap pull request reaches the bottle' diff -u - "$scratch/tap-bottle.yml" <<'YAML'
    needs: [reuse-build, publish, tap]
    if: ${{ !cancelled() && needs.publish.result == 'success' && needs.tap.result == 'success' && needs.tap.outputs.state == 'open' }}
YAML

# Older release tags dispatch without mark_publish and expect the original title.
check 'bottle: the publishing title suffix requires an explicit opt-in' \
  grep -qFx "run-name: Homebrew bottle \${{ inputs.release_tag || 'rehearsal' }} \${{ inputs.tap_sha }}\${{ inputs.mark_publish && inputs.publish && ' publish' || '' }}" \
  .github/workflows/homebrew-bottle.yml

# A digest that depends on the archive's name alone.
fake_digest() { printf '%s' "$1" | sha256sum | cut -d' ' -f1; }
digest_of() { fake_digest "$1"; }

render "$fixtures/hgl.rb" "$scratch/hgl.rb"
render "$fixtures/hgl-debug.rb" "$scratch/hgl-debug.rb"

check 'the Linux and macOS archives move to the release' \
  grep -qFx -e "    url \"https://github.com/$GITHUB_REPOSITORY/releases/download/$VERSION/hgl-$VERSION-linux-x86_64.tar.gz\"" \
    -e "    url \"https://github.com/$GITHUB_REPOSITORY/releases/download/$VERSION/hgl-$VERSION-macos-arm64.tar.gz\"" \
    "$scratch/hgl.rb"
check 'each source checksum is the archive digest' \
  grep -qFx "    sha256 \"$(digest_of "hgl-$VERSION-linux-x86_64.tar.gz")\"" "$scratch/hgl.rb"
check 'the debug archive moves to the release' \
  grep -qFx "  sha256 \"$(digest_of "hgl-debug-$VERSION-macos-arm64.tar.gz")\"" "$scratch/hgl-debug.rb"
check 'the previous bottle stanza is gone' bash -c '! grep -Eq "bottle do|0\.2\.13" "$1" "$2"' _ "$scratch/hgl.rb" "$scratch/hgl-debug.rb"

render "$scratch/hgl.rb" "$scratch/hgl.again.rb"
check 'rendering a rendered formula changes nothing' cmp "$scratch/hgl.rb" "$scratch/hgl.again.rb"

awk '/^  license / { print; print "  revision 1"; next } { print }' \
  "$fixtures/hgl.rb" > "$scratch/revised.rb"
render "$scratch/revised.rb" "$scratch/revised-next.rb"
check 'a new release resets the formula revision' cmp "$scratch/hgl.rb" "$scratch/revised-next.rb"
awk '/^  license / { print; print "  revision 1"; next } { print }' \
  "$scratch/hgl.rb" > "$scratch/revised.rb"
render "$scratch/revised.rb" "$scratch/revised-again.rb"
check 'rendering the same release keeps its revision' cmp "$scratch/revised.rb" "$scratch/revised-again.rb"

# Only URLs, checksums and the stanza differ from the original.
check 'the rendered formula keeps every other line' bash -c '
  ! diff "$1" "$2" | grep "^[<>]" | grep -Ev "url \"|sha256 |root_url|bottle do|^[<>]   end$|^[<>] *$"' \
  _ "$fixtures/hgl.rb" "$scratch/hgl.rb"

# The stanza of the original round-trips.
awk '/^  bottle do$/ { copying = 1 } copying { print } /^  end$/ && copying { exit }' "$fixtures/hgl.rb" > "$scratch/old-stanza"
strip_bottle "$fixtures/hgl.rb" "$scratch/plain.rb"
with_bottle "$scratch/plain.rb" "$scratch/old-stanza" "$scratch/restored.rb"
check 'strip then insert restores the formula' cmp "$fixtures/hgl.rb" "$scratch/restored.rb"

sha=$(digest_of bottle)
cat > "$scratch/stanza" <<STANZA
  bottle do
    root_url "https://github.com/$GITHUB_REPOSITORY/releases/download/$VERSION"
    sha256 cellar: :any, arm64_tahoe: "$sha"
  end
STANZA
check 'a stanza for this release is accepted' check_stanza "$scratch/stanza"
with_bottle "$scratch/hgl.rb" "$scratch/stanza" "$scratch/bottled.rb"
strip_bottle "$scratch/bottled.rb" "$scratch/unbottled.rb"
check 'a bottled formula strips to the rendered one' cmp "$scratch/hgl.rb" "$scratch/unbottled.rb"

sed 's#download/[^"]*#download/0.2.13#' "$scratch/stanza" > "$scratch/old-release-stanza"
rejects "another release's stanza is refused" check_stanza "$scratch/old-release-stanza"
sed 's/arm64_tahoe/arm64_sequoia/' "$scratch/stanza" > "$scratch/other-tag-stanza"
rejects "another platform's stanza is refused" check_stanza "$scratch/other-tag-stanza"
sed 's/^    sha256 .*/&\n    sha256 cellar: :any, arm64_tahoe: "'"$sha"'"/' "$scratch/stanza" > "$scratch/two-stanza"
rejects 'a stanza with two checksums is refused' check_stanza "$scratch/two-stanza"

grep -v '^  sha256' "$fixtures/hgl-debug.rb" > "$scratch/no-sha.rb"
rejects 'a url without its checksum is refused' render "$scratch/no-sha.rb" "$scratch/out.rb"
sed 's#^  url .*#&\n  url "https://github.com/hhenson/hgl-compiler/releases/download/0.2.13/hgl-debug-0.2.13-macos-arm64.tar.gz"#' \
  "$fixtures/hgl-debug.rb" > "$scratch/two-urls.rb"
rejects 'two urls in a row are refused' render "$scratch/two-urls.rb" "$scratch/out.rb"

# --- The steps that call GitHub, against a stand-in `gh` -----------------------

# The script's own digest_of again, which checks the release's digests.
source scripts/release-tap.sh

main_sha=$(printf m | sha256sum | cut -c1-40)
head_sha=$(printf h | sha256sum | cut -c1-40)
bottle_sha=$(fake_digest bottle)
calls=$scratch/calls
scenario=none
asset_ids='{}'
# True while the publishing run has yet to upload its bottle.
late=false
release_json() {
  jq -nc --arg v "$VERSION" --arg b "$bottle_sha" --argjson late "$late" '
    def a($n; $id; $d): {name: $n, id: $id, state: "uploaded", digest: "sha256:\($d)"};
    {draft: false, assets: ([
      a("hgl-\($v)-linux-x86_64.tar.gz.sha256"; 1; "0"), a("hgl-\($v)-macos-arm64.tar.gz.sha256"; 2; "0"),
      a("hgl-debug-\($v)-macos-arm64.tar.gz.sha256"; 3; "0"),
      a("hgl-\($v)-linux-x86_64.tar.gz"; 4; "'"$(fake_digest "hgl-$VERSION-linux-x86_64.tar.gz")"'"),
      a("hgl-\($v)-macos-arm64.tar.gz"; 5; "'"$(fake_digest "hgl-$VERSION-macos-arm64.tar.gz")"'"),
      a("hgl-debug-\($v)-macos-arm64.tar.gz"; 6; "'"$(fake_digest "hgl-debug-$VERSION-macos-arm64.tar.gz")"'"),
      a("hgl-\($v).arm64_tahoe.bottle.tar.gz"; 7; $b)]
      | if $late then map(select(.id != 7)) else . end)}'
}
gh() {
  local args="$*" stdin=''
  late=false
  case $scenario in
    late|running) [[ -e $scratch/published ]] || late=true ;;
  esac
  [[ $args != *'--input -'* ]] || stdin=$(cat)
  printf '%s | %s\n' "$args" "$stdin" >> "$calls"
  case $args in
    "api repos/$GITHUB_REPOSITORY/releases/tags/$VERSION") release_json ;;
    "api repos/$GITHUB_REPOSITORY/commits/refs/tags/$VERSION --jq .sha") echo "$RELEASE_COMMIT" ;;
    *"releases/assets/1"|*"releases/assets/2"|*"releases/assets/3")
      case $args in *assets/1) n=hgl-$VERSION-linux-x86_64.tar.gz ;; *assets/2) n=hgl-$VERSION-macos-arm64.tar.gz ;;
        *) n=hgl-debug-$VERSION-macos-arm64.tar.gz ;; esac
      printf '%s  %s\n' "$(fake_digest "$n")" "$n" ;;
    "api repos/$TAP_REPO/git/ref/heads/main --jq .object.sha") echo "$main_sha" ;;
    "api -H Accept: application/vnd.github.raw+json repos/$TAP_REPO/contents/Formula/"*"?ref=$main_sha")
      f=${args##*Formula/}; f=${f%%.rb*}; cat "$fixtures/$f.rb" ;;
    "api -H Accept: application/vnd.github.raw+json repos/$TAP_REPO/contents/Formula/"*"?ref=$head_sha")
      f=${args##*Formula/}; f=${f%%.rb*}
      if [[ $f == hgl && $scenario == bottled ]]; then cat "$scratch/bottled.rb"; else cat "$scratch/$f.rb"; fi ;;
    "api repos/$TAP_REPO/pulls?head=hhenson:codex/hgl-$VERSION"*)
      case $scenario in
        none|patch-fails|branch-read-fails) echo '[]' ;;
        *) jq -nc --arg h "$head_sha" '[{number: 7, state: "open", merged_at: null, head: {sha: $h}, merge_commit_sha: null}]' ;;
      esac ;;
    "api -X POST repos/$TAP_REPO/git/blobs"*) printf 'blob%s\n' "$RANDOM" ;;
    "api repos/$TAP_REPO/git/commits/$main_sha --jq .tree.sha") echo tree0 ;;
    "api -X POST repos/$TAP_REPO/git/trees"*) echo tree1 ;;
    "api -X POST repos/$TAP_REPO/git/commits"*) echo "$head_sha" ;;
    "api repos/$TAP_REPO/git/ref/heads/codex/hgl-$VERSION") [[ $scenario == patch-fails ]] ;;
    "api -X PATCH repos/$TAP_REPO/git/refs/heads/"*) return 1 ;;
    "api -X POST repos/$TAP_REPO/git/refs"*) [[ $scenario != branch-read-fails ]] ;;
    "api -X POST repos/$TAP_REPO/pulls"*) echo 7 ;;
    "workflow run homebrew-bottle.yml"*"-F publish=true -F mark_publish=true") touch "$scratch/dispatched" ;;
    "api repos/$GITHUB_REPOSITORY/actions/runs/99 --jq"*)
      if [[ $scenario == running && ! -e $scratch/status-failed ]]; then
        touch "$scratch/status-failed"
        return 1
      fi
      touch "$scratch/published"
      echo 'completed success' ;;
    "api repos/$GITHUB_REPOSITORY/actions/workflows/homebrew-bottle.yml/runs"*)
      local publishing=success
      case $scenario in
        late) [[ -e $scratch/dispatched ]] || publishing=absent ;;
        running) publishing=running ;;
      esac
      jq -nc --arg t "Homebrew bottle $VERSION $head_sha" --arg p "$publishing" '
        {workflow_runs: (
          [{id: 100, display_title: $t, status: "completed",
            conclusion: "success", created_at: "2099-01-02T00:00:00Z"}] +
          if $p == "absent" then [] else
            [{id: 99, display_title: ($t + " publish"), created_at: "2099-01-01T00:00:00Z"} +
              if $p == "running" then {status: "in_progress", conclusion: null}
              else {status: "completed", conclusion: "success"} end]
          end)}' ;;
    "api repos/$GITHUB_REPOSITORY/actions/runs/99/artifacts")
      jq -nc --arg v "$VERSION" '{artifacts: [{id: 55, expired: false, created_at: "2026-12-06T00:00:00Z",
        name: "hgl-\($v)-arm64-tahoe-bottle-1"}]}' ;;
    "api repos/$GITHUB_REPOSITORY/actions/artifacts/55/zip") cat "$scratch/bottle.zip" ;;
    "api repos/$TAP_REPO/contents/Formula/hgl.rb?ref=$head_sha --jq .sha") echo blob-head ;;
    "api -X PUT repos/$TAP_REPO/contents/Formula/hgl.rb"*) ;;
    *) echo "unexpected gh call: $args" >&2; return 1 ;;
  esac
}

in_flow() { # a fresh step output and call log, then the command
  : > "$GITHUB_OUTPUT"; : > "$calls"
  rm -rf "$scratch"/tap.* "$scratch/dispatched" "$scratch/published" "$scratch/status-failed"
  "$@"
}

scenario=none
in_flow open_pr > /dev/null
check 'open: no pull request yet opens one with one commit of both formulas' \
  grep -q "^api -X POST repos/$TAP_REPO/pulls " "$calls"
check 'open: it records the pull request and its head' \
  grep -Fxq "head=$head_sha" "$GITHUB_OUTPUT"
check 'open: both rendered formulas are committed' \
  [ "$(grep -c "git/blobs" "$calls")" = 2 ]
check 'open: no pull request is merged' bash -c '! grep -q "merge" "$1"' _ "$calls"

scenario=patch-fails
rejects 'open: a failed update of a leftover branch stops the step' in_flow open_pr
check 'open: a failed update opens no pull request' bash -c '! grep -q "POST.*pulls" "$1"' _ "$calls"
scenario=branch-read-fails
rejects 'open: a failed branch lookup followed by failed creation stops the step' in_flow open_pr
check 'open: failed branch creation opens no pull request' bash -c '! grep -q "POST.*pulls" "$1"' _ "$calls"

# The head of the opened pull request, then its bottle step.
cp "$scratch/hgl.rb" "$scratch/hgl.rb.keep"
scenario=open
in_flow open_pr > /dev/null
check 'open: an open pull request holding the rendered formulas is accepted' \
  grep -Fxq 'state=open' "$GITHUB_OUTPUT"
check 'open: and none is opened again' bash -c '! grep -q "POST.*pulls" "$1"' _ "$calls"

jq -nc --arg v "$VERSION" --arg h "$head_sha" --arg s "$bottle_sha" \
  '{release_tag: $v, tap_sha: $h, filename: "hgl-\($v).arm64_tahoe.bottle.tar.gz", sha256: $s}' > "$scratch/manifest.json"
cp "$scratch/stanza" "$scratch/bottle.rb"
(cd "$scratch" && zip -q bottle.zip bottle.rb manifest.json)
export PR_STATE=open PR_NUMBER=7 PR_HEAD=$head_sha
in_flow add_bottle > /dev/null
check 'bottle: the stanza is added to the pull request branch' \
  grep -q "^api -X PUT repos/$TAP_REPO/contents/Formula/hgl.rb -f message=hgl $VERSION bottle" "$calls"
check 'bottle: the update is of the reviewed head blob' grep -q -- '-f sha=blob-head' "$calls"
check 'bottle: a successful publishing run is reused despite a newer read-only success' \
  bash -c '! grep -q "workflow run" "$1" && grep -q "/runs/99/artifacts" "$1"' _ "$calls"

# Only a read-only run exists when the step starts.
scenario=late
in_flow add_bottle > /dev/null
check 'bottle: a read-only success does not prevent a publishing dispatch' \
  grep -q '^workflow run homebrew-bottle.yml ' "$calls"
check 'bottle: and then adds the stanza' grep -q "^api -X PUT repos/$TAP_REPO/contents/Formula/hgl.rb" "$calls"

sleep() { :; }
scenario=running
in_flow add_bottle > /dev/null
check 'bottle: an in-progress publishing run prevents another dispatch' \
  bash -c '! grep -q "workflow run" "$1"' _ "$calls"
check 'bottle: a failed status read is retried' \
  [ "$(grep -c '/runs/99 --jq' "$calls")" = 2 ]
check 'bottle: the resumed run adds the stanza' grep -q "^api -X PUT repos/$TAP_REPO/contents/Formula/hgl.rb" "$calls"

scenario=bottled
in_flow add_bottle > /dev/null
check 'bottle: a head that has the stanza gets none again' bash -c '! grep -q "PUT" "$1"' _ "$calls"
PR_STATE=merged in_flow add_bottle > /dev/null
check 'bottle: a merged pull request gets none' bash -c '! grep -q "PUT" "$1"' _ "$calls"

echo 'release-tap: all checks passed'
