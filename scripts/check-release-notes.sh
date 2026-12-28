#!/usr/bin/env bash
# Check release notes and their examples against the merge base.
set -eu

base=$(git merge-base HEAD "${1:-origin/main}")
corrections=docs/release-note-corrections.txt
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT

# Include both sides of a move, and include new local files before staging.
git diff --no-renames --name-only -z "$base" -- docs/releases/ > "$scratch/paths"
git ls-files --others --exclude-standard -z -- docs/releases/ >> "$scratch/paths"
[ -s "$scratch/paths" ] || exit 0

# Read the repository's workspace version declaration, without running Cargo.
workspace_version() {
    awk '
        /^[[:space:]]*\[workspace\.package\][[:space:]]*(#.*)?$/ { package = 1; next }
        /^[[:space:]]*\[/ { package = 0 }
        package && /^[[:space:]]*version[[:space:]]*=[[:space:]]*"[0-9]+\.[0-9]+\.[0-9]+"[[:space:]]*(#.*)?$/ {
            split($0, fields, "\"")
            print fields[2]
            exit
        }
    ' "$@"
}

git show "$base:Cargo.toml" > "$scratch/base-cargo"
before=$(workspace_version "$scratch/base-cargo")
version=$(workspace_version Cargo.toml)
if [[ -z $before || -z $version ]]; then
    echo 'Could not read the workspace version from Cargo.toml in the checkout and its merge base.' >&2
    exit 1
fi

git ls-tree --name-only "$base" -- "$corrections" > "$scratch/base-list"
if [ -s "$scratch/base-list" ]; then
    git show "$base:$corrections" > "$scratch/base-corrections"
else
    : > "$scratch/base-corrections"
fi

# A reason already in the base applies to the earlier correction only.
is_correction() {
    local release=$1 entry
    [[ $release =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && -f $corrections ]] || return 1
    git cat-file -e "$base:docs/releases/$release.md" 2>/dev/null || return 1
    while IFS= read -r entry || [[ -n $entry ]]; do
        if [[ $entry == "$release "* && ${entry#* } == *[![:space:]]* ]] &&
            ! grep -Fxq -- "$entry" "$scratch/base-corrections"; then
            return 0
        fi
    done < "$corrections"
    return 1
}

while IFS= read -r -d '' path; do
    name=${path#docs/releases/}
    if [[ $version != "$before" && ( $name == "$version.md" || $name == "$version/"* ) ]]; then
        continue
    fi
    if [[ $name == */* || $name == *.md ]]; then
        release=${name%%/*}
        [[ $name == */* ]] || release=${release%.md}
        if is_correction "$release"; then
            continue
        fi
    fi
    printf 'Put new release text in the next release’s notes or record a correction to an existing version in %s before editing %s.\n' "$corrections" "$path" >&2
    exit 1
done < "$scratch/paths"
