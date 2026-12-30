#!/usr/bin/env bash
# The Homebrew tap steps a release tag run ends with (docs/releases.md).
#
#   release-tap.sh open    Open the tap pull request that moves Formula/hgl.rb
#                          and Formula/hgl-debug.rb to the release, or check
#                          the one found, open or merged.
#   release-tap.sh bottle  Run **Homebrew bottle** against that pull request's
#                          head and add its stanza to the pull request.
#
# Neither merges anything: the operator reviews and merges the tap pull
# request. Runs after the release is published, in a job with the token of
# the App installed on the tap alone (scripts/tap-app-token.sh).
#
# Environment: GITHUB_REPOSITORY, GITHUB_SERVER_URL, GITHUB_RUN_ID,
# RUNNER_TEMP and GH_TOKEN (the run's own token) as Actions sets them;
# TAP_REPO, VERSION (the release tag) and TAP_APP_TOKEN. `open` also takes
# RELEASE_COMMIT, the commit the run verified. `bottle` also takes PR_NUMBER,
# PR_HEAD and PR_STATE, which `open` wrote to its step output.
set -euo pipefail

fail() { echo "::error::$*" >&2; exit 1; }
# Tap calls carry the token minted for the tap alone.
tap_gh() { GH_TOKEN=$TAP_APP_TOKEN gh "$@"; }

# --- Formula text ------------------------------------------------------------

# Matches an archive URL line: indent, release tag, name, `-debug`, platform.
url_line='^([[:space:]]*)url "https://github\.com/[^/"]+/[^/"]+/releases/download/([^/"]+)/(hgl(-debug)?)-[0-9][0-9.]*-([a-z0-9_]+-[a-z0-9_]+)\.tar\.gz"$'
sha_line='^([[:space:]]*)sha256 "[0-9a-f]{64}"$'

# render IN OUT: the formula IN moved to $VERSION. Each archive URL names the
# release's archive, each source sha256 is its digest from `digest_of`, and
# the previous release's bottle stanza is gone. A new version resets the
# formula revision. Rendering a rendered formula changes nothing.
render() {
  local in=$1 out=$2 line pending='' asset digest urls=0 moved=false
  strip_bottle "$in" "$out.stripped"
  : > "$out"
  while IFS= read -r line; do
    if [[ $line =~ $url_line ]]; then
      [[ -z $pending ]] || fail "$in: a url line has no sha256 line."
      [[ ${BASH_REMATCH[2]} == "$VERSION" ]] || moved=true
      asset="${BASH_REMATCH[3]}-$VERSION-${BASH_REMATCH[5]}.tar.gz"
      printf '%surl "https://github.com/%s/releases/download/%s/%s"\n' \
        "${BASH_REMATCH[1]}" "$GITHUB_REPOSITORY" "$VERSION" "$asset" >> "$out"
      pending=$asset
      urls=$((urls + 1))
    elif [[ $line =~ $sha_line ]]; then
      [[ -n $pending ]] || fail "$in: a sha256 line follows no url line."
      digest=$(digest_of "$pending") || exit 1
      printf '%ssha256 "%s"\n' "${BASH_REMATCH[1]}" "$digest" >> "$out"
      pending=''
    else
      printf '%s\n' "$line" >> "$out"
    fi
  done < "$out.stripped"
  if $moved; then
    awk '!/^  revision[[:space:]]+[0-9]+([[:space:]]*(#.*)?)$/' "$out" > "$out.stripped"
    mv "$out.stripped" "$out"
  fi
  rm -f "$out.stripped"
  [[ -z $pending && $urls -gt 0 ]] || fail "$in: expected each url line to have a sha256 line, and at least one."
  # No other release's archive survives.
  if grep -o 'releases/download/[^/"]*' "$out" | grep -qvx "releases/download/$VERSION"; then
    fail "$in: a URL still names another release."
  fi
}

# strip_bottle IN OUT: IN without its bottle stanza and the blank line after it.
strip_bottle() {
  awk '
    /^  bottle do$/ { skip = 1; next }
    skip { if ($0 == "  end") { skip = 0; blank = 1 } ; next }
    blank { blank = 0; if ($0 == "") next }
    { print }
  ' "$1" > "$2"
}

has_bottle() { grep -q '^  bottle do$' "$1"; }

# check_stanza FILE: FILE holds exactly the stanza this release's bottle
# run generates: the release's root_url and one arm64_tahoe checksum.
check_stanza() {
  local root="https://github.com/$GITHUB_REPOSITORY/releases/download/$VERSION"
  local sha_re='^    sha256 cellar: :any(_skip_relocation)?, +arm64_tahoe: "[0-9a-f]{64}"$'
  [[ $(wc -l < "$1") -eq 4 && $(sed -n 1p "$1") == '  bottle do' &&
    $(sed -n 2p "$1") == "    root_url \"$root\"" && $(sed -n 3p "$1") =~ $sha_re &&
    $(sed -n 4p "$1") == '  end' ]] ||
    fail "$1: not this release's root_url and one arm64_tahoe checksum."
}

# with_bottle IN STANZA OUT: IN, a rendered formula, with the stanza
# after its license line.
with_bottle() {
  awk -v stanza="$2" '
    { print }
    /^  license / && !done { print ""; while ((getline l < stanza) > 0) print l; done = 1 }
    END { if (!done) exit 1 }
  ' "$1" > "$3" || fail "$1: no license line to put the bottle stanza after."
}

# --- Release and tap ---------------------------------------------------------

api="repos/${GITHUB_REPOSITORY:-}"
tap="repos/${TAP_REPO:-}"
branch="codex/hgl-${VERSION:-}"
formulas=(hgl hgl-debug)

# download ASSET FILE: a published asset of the release.
download() {
  local id
  id=$(jq -r --arg n "$1" '.assets[] | select(.name == $n and .state == "uploaded") | .id' <<< "$release")
  [[ $id =~ ^[0-9]+$ ]] || fail "Release $VERSION has no asset $1."
  gh api -H 'Accept: application/octet-stream' "$api/releases/assets/$id" > "$2"
}

# digest_of ARCHIVE: its SHA-256 from the published sidecar, which must be
# the digest GitHub computed for the archive itself.
digest_of() {
  local sidecar="$work/checksums/$1.sha256" digest
  if [[ ! -f $sidecar ]]; then download "$1.sha256" "$sidecar"; fi
  read -r digest _ < "$sidecar"
  [[ $digest =~ ^[0-9a-f]{64}$ ]] || fail "Unexpected checksum in $1.sha256."
  jq -e --arg n "$1" --arg d "sha256:$digest" \
    'any(.assets[]; .name == $n and .state == "uploaded" and .digest == $d)' <<< "$release" >/dev/null ||
    fail "The published $1.sha256 does not match the release's digest of $1."
  printf '%s\n' "$digest"
}

# tap_file REF FORMULA OUT: the formula at a tap commit.
tap_file() {
  [[ $1 =~ ^[0-9a-f]{40}$ ]] || fail "Unexpected tap commit $1."
  tap_gh api -H 'Accept: application/vnd.github.raw+json' "$tap/contents/Formula/$2.rb?ref=$1" > "$3" ||
    fail "Cannot read Formula/$2.rb at $1 in $TAP_REPO."
}

# start: check the release is the verified one and fetch its metadata.
start() {
  work=$(mktemp -d "$RUNNER_TEMP/tap.XXXXXX")
  mkdir "$work/checksums" "$work/found" "$work/rendered"
  # REST lookups by tag return published releases only.
  release=$(gh api "$api/releases/tags/$VERSION") || fail "Release $VERSION is not published."
  jq -e '.draft == false and (.assets | type == "array")' <<< "$release" >/dev/null ||
    fail "Release $VERSION is not published."
}

# check_found REF: the formulas of the tap at REF are the rendered ones, the
# first with at most this release's bottle stanza. Prints `bottled` or `plain`.
check_found() {
  local f state=plain
  for f in "${formulas[@]}"; do tap_file "$1" "$f" "$work/found/$f.rb"; done
  cmp -s "$work/found/hgl-debug.rb" "$work/rendered/hgl-debug.rb" ||
    fail "Tap: Formula/hgl-debug.rb at $1 is not the rendered formula."
  if has_bottle "$work/found/hgl.rb"; then
    awk '/^  bottle do$/ { copying = 1 } copying { print } /^  end$/ && copying { exit }' \
      "$work/found/hgl.rb" > "$work/found/stanza"
    check_stanza "$work/found/stanza"
    state=bottled
  fi
  strip_bottle "$work/found/hgl.rb" "$work/found/hgl.plain.rb"
  cmp -s "$work/found/hgl.plain.rb" "$work/rendered/hgl.rb" ||
    fail "Tap: Formula/hgl.rb at $1 is not the rendered formula."
  printf '%s\n' "$state"
}

open_pr() {
  [[ -n ${TAP_APP_TOKEN:-} ]] || fail "No tap token: set the TAP_APP_ID variable and the TAP_APP_PRIVATE_KEY secret."
  [[ ${VERSION:-} =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail 'VERSION is not a bare release tag.'
  start
  [[ $(gh api "$api/commits/refs/tags/$VERSION" --jq .sha 2>/dev/null) == "$RELEASE_COMMIT" ]] ||
    fail 'The release tag no longer points to the verified commit.'

  local main f prs count number refs ref result state head
  main=$(tap_gh api "$tap/git/ref/heads/main" --jq .object.sha)
  [[ $main =~ ^[0-9a-f]{40}$ ]] || fail "Unexpected main of $TAP_REPO."
  for f in "${formulas[@]}"; do
    tap_file "$main" "$f" "$work/found/$f.main.rb"
    render "$work/found/$f.main.rb" "$work/rendered/$f.rb"
  done

  prs=$(tap_gh api "$tap/pulls?head=${TAP_REPO%/*}:$branch&base=main&state=all&per_page=100" |
    jq -c '[.[] | select(.state == "open" or .merged_at != null)
      | {number, merged: (.merged_at != null), head: .head.sha, merge: .merge_commit_sha}]')
  count=$(jq length <<< "$prs")

  if [[ $count == 0 ]]; then
    strip_bottle "$work/found/hgl.main.rb" "$work/found/hgl.main.plain.rb"
    if cmp -s "$work/found/hgl.main.plain.rb" "$work/rendered/hgl.rb" &&
      cmp -s "$work/found/hgl-debug.main.rb" "$work/rendered/hgl-debug.rb"; then
      echo "The tap's main already holds hgl $VERSION; opening none."
      printf 'state=merged\nnumber=\nhead=%s\n' "$main" >> "$GITHUB_OUTPUT"
      return
    fi
    head=$(commit_formulas "$main") || exit 1
    local body="\`Formula/hgl.rb\` and \`Formula/hgl-debug.rb\` for [hgl $VERSION]($GITHUB_SERVER_URL/$GITHUB_REPOSITORY/releases/tag/$VERSION), rendered from the published archives' digests in [this run]($GITHUB_SERVER_URL/$GITHUB_REPOSITORY/actions/runs/$GITHUB_RUN_ID). The release's bottle stanza follows from the bottle run in that run. Merge when both are reviewed."
    number=$(tap_gh api -X POST "$tap/pulls" -f title="hgl $VERSION" -f head="$branch" -f base=main \
      -f body="$body" --jq .number)
    echo "Opened tap pull request #$number at $head."
    printf 'state=open\nnumber=%s\nhead=%s\n' "$number" "$head" >> "$GITHUB_OUTPUT"
    return
  fi
  [[ $count == 1 ]] || fail "$count tap pull requests for $branch, open or merged; expected one."

  number=$(jq -r '.[0].number' <<< "$prs")
  [[ $number =~ ^[0-9]+$ ]] || fail 'Unexpected tap pull request number.'
  head=$(jq -r '.[0].head' <<< "$prs")
  refs=$head
  state=open
  if jq -e '.[0].merged' <<< "$prs" >/dev/null; then
    refs+=" $(jq -r '.[0].merge' <<< "$prs")"
    state=merged
  fi
  for ref in $refs; do
    result=$(check_found "$ref") || exit 1
    echo "Tap pull request #$number at $ref is valid ($result)."
  done
  printf 'state=%s\nnumber=%s\nhead=%s\n' "$state" "$number" "$head" >> "$GITHUB_OUTPUT"
}

# commit_formulas PARENT: one commit on the release's tap branch, from the
# tap's main, holding the rendered formulas. Prints its SHA.
commit_formulas() {
  local parent=$1 f blob entries='[]' tree commit
  for f in "${formulas[@]}"; do
    blob=$(tap_gh api -X POST "$tap/git/blobs" -f encoding=base64 \
      -f content="$(base64 < "$work/rendered/$f.rb" | tr -d '\n')" --jq .sha)
    entries=$(jq -c --arg path "Formula/$f.rb" --arg sha "$blob" \
      '. + [{path: $path, mode: "100644", type: "blob", sha: $sha}]' <<< "$entries")
  done
  tree=$(jq -nc --arg base "$(tap_gh api "$tap/git/commits/$parent" --jq .tree.sha)" --argjson tree "$entries" \
    '{base_tree: $base, tree: $tree}' | tap_gh api -X POST "$tap/git/trees" --input - --jq .sha)
  commit=$(jq -nc --arg m "hgl $VERSION" --arg t "$tree" --arg p "$parent" \
    '{message: $m, tree: $t, parents: [$p]}' | tap_gh api -X POST "$tap/git/commits" --input - --jq .sha)
  [[ $commit =~ ^[0-9a-f]{40}$ ]] || fail 'Unexpected tap commit.'
  # A branch left by an earlier run that opened no pull request is replaced.
  if tap_gh api "$tap/git/ref/heads/$branch" >/dev/null 2>&1; then
    tap_gh api -X PATCH "$tap/git/refs/heads/$branch" -f sha="$commit" -F force=true >/dev/null ||
      fail "Cannot update tap branch $branch."
  else
    tap_gh api -X POST "$tap/git/refs" -f ref="refs/heads/$branch" -f sha="$commit" >/dev/null ||
      fail "Cannot create tap branch $branch."
  fi
  printf '%s\n' "$commit"
}

# --- The bottle --------------------------------------------------------------

bottle_name() { printf 'hgl-%s.arm64_tahoe.bottle.tar.gz\n' "$VERSION"; }

# bottle_run TITLE [STARTED]: find a publishing run to reuse, or the run
# dispatched since STARTED. On reuse, prefer success over unfinished runs.
bottle_run() {
  gh api "$api/actions/workflows/homebrew-bottle.yml/runs?event=workflow_dispatch&per_page=100" |
    jq -r --arg t "$1" --arg s "${2:-}" '
      [.workflow_runs[] | select(.display_title == $t) |
        select(if $s != "" then .created_at >= $s
          else .conclusion == "success" or (.status != null and .status != "completed") end)]
      | sort_by((($s == "") and .conclusion == "success"), .created_at)
      | last | .id // empty'
}

add_bottle() {
  [[ -n ${TAP_APP_TOKEN:-} ]] || fail "No tap token: set the TAP_APP_ID variable and the TAP_APP_PRIVATE_KEY secret."
  [[ ${PR_STATE:-} == open && ${PR_NUMBER:-} =~ ^[0-9]+$ && ${PR_HEAD:-} =~ ^[0-9a-f]{40}$ ]] || {
    echo "Tap pull request is ${PR_STATE:-absent}; adding no bottle."
    return
  }
  start
  local title="Homebrew bottle $VERSION $PR_HEAD publish" name started run status artifact stanza sha old
  name=$(bottle_name)
  tap_file "$PR_HEAD" hgl "$work/found/hgl.rb"
  if has_bottle "$work/found/hgl.rb"; then
    echo "Tap pull request #$PR_NUMBER already holds the bottle stanza."
    return
  fi

  run=$(bottle_run "$title")
  if [[ -z $run ]]; then
    # A published bottle is never replaced, so a second build would fail.
    if jq -e --arg n "$name" 'any(.assets[]; .name == $n)' <<< "$release" >/dev/null; then
      fail "Release $VERSION has $name but no reusable publishing run for $PR_HEAD; add its stanza by hand."
    fi
    started=$(date -u +%Y-%m-%dT%H:%M:%SZ)
    gh workflow run homebrew-bottle.yml --repo "$GITHUB_REPOSITORY" --ref main \
      -f release_tag="$VERSION" -f tap_sha="$PR_HEAD" -F publish=true -F mark_publish=true
    for _ in $(seq 1 30); do
      run=$(bottle_run "$title" "$started") || run=
      [[ -z $run ]] || break
      sleep 10
    done
    [[ -n $run ]] || fail 'The bottle run did not start.'
  fi
  echo "Waiting for the bottle run: $GITHUB_SERVER_URL/$GITHUB_REPOSITORY/actions/runs/$run"
  # 50 minutes: the run's own limit is 25 for the bottle and 10 to publish.
  for _ in $(seq 1 100); do
    status=$(gh api "$api/actions/runs/$run" --jq '.status + " " + (.conclusion // "")') ||
      status='status unavailable'
    [[ $status != completed* ]] || break
    sleep 30
  done
  [[ $status == 'completed success' ]] || fail "The bottle run $run did not succeed (last status: '$status')."

  artifact=$(gh api "$api/actions/runs/$run/artifacts" | jq -r --arg v "$VERSION" \
    '[.artifacts[] | select(.expired == false and (.name | startswith("hgl-\($v)-arm64-tahoe-bottle-")))]
      | sort_by(.created_at) | last | .id // empty')
  [[ $artifact =~ ^[0-9]+$ ]] || fail "The bottle run $run left no bottle artifact."
  mkdir "$work/bottle"
  gh api "$api/actions/artifacts/$artifact/zip" > "$work/bottle.zip"
  unzip -q "$work/bottle.zip" -d "$work/bottle"

  # The artifact is checked against the release and the tap commit it was built for.
  # The release as it is now: the bottle run published the bottle after `start`
  # read it.
  release=$(gh api "$api/releases/tags/$VERSION") || fail "Release $VERSION is not readable."
  sha=$(jq -er --arg v "$VERSION" --arg tap "$PR_HEAD" --arg n "$name" '
    select(.release_tag == $v and .tap_sha == $tap and .filename == $n)
    | .sha256 | select(test("^[a-f0-9]{64}$"))' "$work/bottle/manifest.json") ||
    fail "The bottle manifest is not for hgl $VERSION at $PR_HEAD."
  jq -e --arg n "$name" --arg d "sha256:$sha" \
    'any(.assets[]; .name == $n and .state == "uploaded" and .digest == $d)' <<< "$release" >/dev/null ||
    fail "The release has no $name with the bottle run's checksum."
  stanza="$work/bottle/bottle.rb"
  check_stanza "$stanza"
  grep -q "arm64_tahoe: \"$sha\"\$" "$stanza" || fail 'The stanza does not carry the manifest checksum.'

  with_bottle "$work/found/hgl.rb" "$stanza" "$work/hgl.bottled.rb"
  # The blob of the reviewed head: the update fails if the branch has moved.
  old=$(tap_gh api "$tap/contents/Formula/hgl.rb?ref=$PR_HEAD" --jq .sha)
  tap_gh api -X PUT "$tap/contents/Formula/hgl.rb" -f message="hgl $VERSION bottle" \
    -f content="$(base64 < "$work/hgl.bottled.rb" | tr -d '\n')" -f branch="$branch" -f sha="$old" >/dev/null
  echo "Added the bottle stanza to tap pull request #$PR_NUMBER."
}

main() {
  case ${1:-} in
    open) open_pr ;;
    bottle) add_bottle ;;
    *) fail 'Usage: release-tap.sh open|bottle' ;;
  esac
}

# Sourced by scripts/check-release-tap.sh, which runs the text functions alone.
if [[ ${BASH_SOURCE[0]} == "$0" ]]; then main "$@"; fi
