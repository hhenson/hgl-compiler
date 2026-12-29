#!/bin/sh
# Refuse a rule that a change adds to docs/rule-length-exceptions.txt: the list may only
# shrink (#1264). The argument is the base's branch or commit.
set -eu
export LC_ALL=C
list=docs/rule-length-exceptions.txt
# A shallow checkout has no merge base: compare with the base itself.
base=$(git merge-base HEAD "$1") || base=$1

there=$(git ls-tree "$base" -- "$list")
if [ -z "$there" ]; then
    echo "check-rule-exceptions: the base has no $list"
    exit 0
fi

before=$(mktemp "${TMPDIR:-/tmp}/hgl-rules.XXXXXXXX")
trap 'rm -f "$before"' EXIT
git show "$base:$list" > "$before"
added=$(sed '/^#/d; /^$/d' "$list" | grep -vxF -f "$before") || [ "$?" -eq 1 ]
if [ -n "$added" ]; then
    printf '%s\n' "$added" | sed "s|^|check-rule-exceptions: |; s|\$| is new in $list: shorten its entry, or link the issue on its reading (docs/rules.md)|" >&2
    exit 1
fi
