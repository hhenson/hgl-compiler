#!/bin/sh
# Refuse a rule that a change adds to docs/rule-length-exceptions.txt: the list may only
# shrink (#1264). The argument is the base's branch or commit.
set -eu
export LC_ALL=C
list=docs/rule-length-exceptions.txt
# A shallow checkout has no merge base: compare with the base itself.
base=$(git merge-base HEAD "$1") || base=$1

if [ ! -r "$list" ]; then
    echo "check-rule-exceptions: cannot read $list" >&2
    exit 1
fi
there=$(git ls-tree "$base" -- "$list")
if [ -z "$there" ]; then
    echo "check-rule-exceptions: the base has no $list"
    exit 0
fi

lists=$(mktemp -d "${TMPDIR:-/tmp}/hgl-rules.XXXXXXXX")
trap 'rm -rf "$lists"' EXIT
git show "$base:$list" > "$lists/before"
# Not a pipe: `sh` would lose a failure of `sed`.
sed '/^#/d; /^$/d' "$list" > "$lists/names"
added=$(grep -vxF -f "$lists/before" "$lists/names") || [ "$?" -eq 1 ]
if [ -n "$added" ]; then
    printf '%s\n' "$added" | sed "s|^|check-rule-exceptions: |; s|\$| is new in $list: shorten its entry, or link the issue on its reading (docs/rules.md)|" >&2
    exit 1
fi
