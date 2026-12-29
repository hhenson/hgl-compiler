#!/usr/bin/env bash
# Prints a release's GitHub body (docs/releases.md, "Release notes"): the
# release note docs/releases/VERSION.md, then GitHub's generated list of
# merged pull requests under "All changes". Run from the repository's root
# with the GitHub CLI signed in. The release workflow publishes with it; to
# replace a published body:
#
#   scripts/release-body.sh VERSION > FILE && gh release edit VERSION --notes-file FILE
#
# Usage: scripts/release-body.sh VERSION [REPOSITORY]
#
#   VERSION     the release's version, which is its tag: 2026.12.1
#   REPOSITORY  OWNER/NAME on GitHub; GITHUB_REPOSITORY, or
#               hhenson/hgl-compiler, when not given
set -euo pipefail

if (( $# < 1 || $# > 2 )); then
    echo "usage: release-body.sh VERSION [REPOSITORY]" >&2
    exit 2
fi
version=$1
repository=${2:-${GITHUB_REPOSITORY:-hhenson/hgl-compiler}}
note=docs/releases/$version.md
if [[ ! -f $note ]]; then
    echo "release-body.sh: no release note $note" >&2
    exit 1
fi

# GitHub generates the list from the previous release to this tag. Its own
# heading is dropped: the list stands under "All changes".
changes=$(gh api "repos/$repository/releases/generate-notes" \
    -f tag_name="$version" --jq .body)
cat "$note"
printf '\n## All changes\n\n'
sed "1{/^## What's Changed\$/d;}" <<<"$changes"
