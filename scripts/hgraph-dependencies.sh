# Library versions used by both SDK provisioning and release packaging.
FMT_VERSION=12.1.0
SPDLOG_VERSION=1.17.0
SIMDJSON_VERSION=4.6.4
# hgraph's own pinned release, which its build fetches from GitHub; a release
# build without network stages it (HGL_RELEASE_SOURCE_DATE).
DATE_VERSION=3.0.4

# Succeeds where COMMIT ($2) is EXPECTED ($1), the commit HGRAPH_COMMIT locks
# HGRAPH_TAG to, and otherwise says why on standard error, naming what COMMIT
# was read from ($3): a staged tree's name, a clone, or an SDK's hgl-sdk.txt.
# A source and stamps that agree with each other on another commit of the tag
# are refused.
require_hgraph_commit() {
    local expected=$1 commit=$2 what=$3
    if [[ ! $expected =~ ^[0-9a-f]{40}$ ]]; then
        echo "HGRAPH_COMMIT must hold hgraph's 40-hex commit, not '$expected'" >&2
        return 1
    fi
    if [[ $commit != "$expected" ]]; then
        echo "$what is hgraph ${commit:-with no commit}, and HGRAPH_COMMIT locks the tag to $expected" >&2
        return 1
    fi
}

# Copies the staged tree `$1` into the directory `$2` (made if absent), and makes
# the copy writable: a builder stages a tree read-only, and the copy is the
# caller's to build in and remove. `cp -a` keeps every mode, and `u+w` adds the
# owner's write bit alone. The options end before the mode, as BSD chmod
# (macOS) reads them: it stops reading options at the mode, so a `--` after it
# is taken for a file name. A GNU chmod reads options after the mode as well,
# so a relative destination is given a `./` that no option can be taken from.
copy_staged_tree() {
    local destination=$2
    [[ $destination == /* ]] || destination=./$destination
    # An explicit return: a caller's `||` list switches `set -e` off in here.
    cp -a -- "$1/." "$destination/" || return
    chmod -R -- u+w "$destination"
}
