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
