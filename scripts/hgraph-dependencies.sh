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

# Succeeds where the file STAMP ($1) holds no NUL and no CR byte: a stamp
# is lines ended by LF, so a CRLF stamp is refused whole, as every reader
# of it refuses one (scripts/tests/sdk-stamps.txt). A command substitution
# drops NUL bytes (silently in Bash 3.2), so a stamp's bytes are checked,
# as they are in the file, before any value is read from it.
stamp_is_text() {
    local size text_size
    size=$(wc -c <"$1") && text_size=$(tr -d '\000\015' <"$1" | wc -c) || return 1
    ((size == text_size))
}

# Prints the value of the one FIELD ($2) line of the SDK stamp STAMP ($1),
# `FIELD=VALUE`, and fails where it has none or more than one, a blank one
# counted, or an empty one: a field of a stamp has one value, compared as
# text. The lines are counted before any is read, as a command substitution
# drops the blank values a trailing line would give. A stamp with a NUL or
# CR byte anywhere has no field.
stamp_field() {
    local count value
    stamp_is_text "$1" || return 1
    count=$(grep -c -- "^$2=" "$1") || true
    [[ $count == 1 ]] || return 1
    value=$(sed -n "s/^$2=//p" "$1")
    [[ -n $value ]] || return 1
    printf '%s\n' "$value"
}

# Checks the build type ($2) of a text stamp ($1). Keep the key so a
# blank or duplicate line cannot look like the omission Release requires.
stamp_matches_build() {
    local lines
    lines=$(sed -n '/^build-type=/p' "$1") || return 1
    if [[ $2 == Release ]]; then
        [[ -z $lines ]]
    else
        [[ $lines == "build-type=$2" ]]
    fi
}

# Succeeds where the SDK stamp STAMP ($1), the hgl-sdk.txt
# provision-hgraph-sdk.sh writes, names hgraph TAG ($2) at COMMIT ($3), built
# without Arrow, as the build type BUILD ($4: Debug, or Release where not
# given, whose stamp has no build-type line), each on one line of its own;
# otherwise says why on standard error.
require_hgraph_stamp() {
    local stamp=$1 tag=$2 commit=$3 build=${4:-Release} field wanted value
    if [[ ! -f $stamp ]]; then
        echo "$stamp does not exist" >&2
        return 1
    fi
    if ! stamp_is_text "$stamp"; then
        echo "$stamp has a NUL or CR byte: it is no stamp of hgraph $tag at $commit" >&2
        return 1
    fi
    for field in tag commit arrow; do
        case $field in
            tag) wanted=$tag ;;
            commit) wanted=$commit ;;
            arrow) wanted=off ;;
        esac
        value=$(stamp_field "$stamp" "$field") || value=
        if [[ $value != "$wanted" ]]; then
            echo "$stamp has not the one line '$field=$wanted': it is not hgraph $tag at $commit built without Arrow" >&2
            return 1
        fi
    done
    if ! stamp_matches_build "$stamp" "$build"; then
        echo "$stamp is not stamped as one $build build" >&2
        return 1
    fi
}

# Prints the git tree ID of the files under DIR ($1), with those of the
# submodules its .gitmodules names left out: an archive of a tag holds its
# files, and its submodules empty. HGRAPH_SOURCE_TREE is this of hgraph's
# tag, and a staged tree of other contents gives another. Git is run on a
# scratch repository of its own; DIR is only read.
hgraph_source_tree() {
    local dir=$1 scratch status=0
    local -a excluded=()
    if [[ -f $dir/.gitmodules ]]; then
        local path
        while read -r path; do
            excluded+=(":(exclude,top)$path")
        done < <(sed -n 's/^[[:space:]]*path[[:space:]]*=[[:space:]]*//p' "$dir/.gitmodules")
    fi
    scratch=$(mktemp -d "${TMPDIR:-/tmp}/hgraph-tree.XXXXXX") || return
    {
        git init --quiet "$scratch" &&
            git --git-dir="$scratch/.git" --work-tree="$dir" -c core.autocrlf=false \
                -c core.fileMode=true -c core.symlinks=true -c core.excludesFile=/dev/null \
                add --all --force -- . ${excluded[@]+"${excluded[@]}"} &&
            git --git-dir="$scratch/.git" write-tree
    } || status=$?
    rm -rf -- "$scratch"
    return "$status"
}
