#!/bin/sh
# Only files already listed with a reason may add Python to the tracked tree.
set -eu
export LC_ALL=C
lists=$(mktemp -d "${TMPDIR:-/tmp}/hgl-python.XXXXXXXX")
trap 'rm -rf "$lists"' EXIT

sed 's/ # .*//; /^#/d; /^$/d' python-allowlist.txt > "$lists/allowed"
sort -u -o "$lists/allowed" "$lists/allowed"
git ls-files -- '*.py' > "$lists/paths"
git grep --threads=1 --cached --no-color -nI -E \
    "^#!.*([/[:space:]\"']|--split-string=|-S)(python|pypy)([0-9]+(\.[0-9]+)*t?)?([[:space:]\"']|$)" \
    > "$lists/shebangs" || [ "$?" -eq 1 ]
sed -n 's/:1:#!.*$//p' "$lists/shebangs" >> "$lists/paths"
sort -u -o "$lists/paths" "$lists/paths"

unexpected=$(comm -23 "$lists/paths" "$lists/allowed")
if [ -n "$unexpected" ]; then
    printf '%s\n' "$unexpected" | sed 's/^/check-python: /; s/$/ is outside python-allowlist.txt/' >&2
    exit 1
fi
