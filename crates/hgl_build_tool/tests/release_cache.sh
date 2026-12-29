#!/usr/bin/env bash
# Invoked by release_cache.rs. Run the package script's actual staging, key,
# restore, audit arguments and publication without building the native SDK.
set -euo pipefail
umask 022
tool=$1
root=$2
target=aarch64-apple-darwin
cargo_target=$root/target
export HGL_RELEASE_NATIVE_CACHE=cache
unset CMAKE_TOOLCHAIN_FILE CFLAGS CXXFLAGS LDFLAGS CPPFLAGS CPATH C_INCLUDE_PATH CPLUS_INCLUDE_PATH
unset CMAKE_{C,CXX}_COMPILER_LAUNCHER HGL_RELEASE_SOURCE_{FMT,SPDLOG,SIMDJSON,DATE}
source scripts/hgraph-dependencies.sh
fail() { echo "$*" >&2; exit 1; }
script=scripts/package-release.sh
sed -n '/^cache_root=/,/^stage_source simdjson /p' "$script" > "$root/stage"
sed -n '/^native_cache=$/,/^fi$/p; /^if \[\[ -n \$native_cache && -d /,/^fi$/p' "$script" > "$root/select"
sed -n '/^audit=(/,/^# This metadata/p' "$script" > "$root/publish"

# Both audits must forbid the whole absolute cache root, including on bypass.
run_tool() {
    case $1 in
        verify|verify-debug)
            local audit_name=$1
            while [[ $# -ge 2 ]]; do
                if [[ $1 == --forbid && $2 == "$root/cache" ]]; then
                    touch "$work/$audit_name"
                    return
                fi
                shift
            done
            fail "$audit_name omitted cache root"
            ;;
        *) "$tool" "$@" ;;
    esac
}
build_tool=(run_tool)

build_native() {
    touch "$work/built"
    mkdir -p "$bundle/libexec/hgraph-sdk" "$bundle/libexec/hgraph-deps"
    for top in "$bundle" "$debug_tree/libexec/hgraph-debug"; do
        mkdir -p "$top/licenses/"{fmt,spdlog,simdjson}
        if [[ -d $work/fmt ]]; then
            cp "$work/fmt/LICENSE" "$top/licenses/fmt/"
        fi
    done
}

prepare() {
    work=$root/$1
    bundle=$work/release
    debug_tree=$work/debug
    mkdir -p "$bundle/licenses" "$debug_tree/libexec/hgraph-debug/licenses"
    source "$root/stage"
    if [[ $1 == switched ]]; then
        rm "$root/current"
        ln -s B "$root/current"
    fi
    source "$root/select"
    if [[ $2 == hit ]]; then
        [[ ! -f $work/built ]] || fail "$1 missed"
    else
        [[ -f $work/built ]] || fail "$1 reused stale contents"
    fi
}
publish() {
    source "$root/publish"
    [[ -f $work/verify && -f $work/verify-debug ]] || fail "missing audits"
}

# Interleave two first writers deterministically. The staged path changes
# between copying A and selecting a key. The later build of B must miss.
for name in A B; do
    mkdir -p "$root/$name/include/fmt"
    echo '#define FMT_VERSION 120100' > "$root/$name/include/fmt/base.h"
    printf '%s' "$name" > "$root/$name/LICENSE"
    chmod 0400 "$root/$name/LICENSE"
done
ln -s A "$root/current"
prepare default miss
(
    export HGL_RELEASE_SOURCE_FMT=$root/current
    prepare switched miss
    publish
)
publish
prepare default-hit hit
publish

for case_name in revised restored public public-hit dangling; do
    export HGL_RELEASE_SOURCE_FMT=$root/current
    case $case_name in
        public) chmod 0444 "$root/B/LICENSE" ;;
        dangling) ln -s missing "$root/B/doc-link" ;;
    esac
    case $case_name in
        restored|public-hit) prepare "$case_name" hit ;;
        *) prepare "$case_name" miss ;;
    esac
    if [[ $case_name == dangling ]]; then
        [[ -z $native_cache ]] || fail "dangling link selected a cache"
    fi
    publish
done

# A toolchain can change without an edit to its entry file.
unset HGL_RELEASE_SOURCE_FMT
export CMAKE_TOOLCHAIN_FILE=$root/toolchain.cmake
echo 'include("${CMAKE_CURRENT_LIST_DIR}/flags.cmake")' > "$CMAKE_TOOLCHAIN_FILE"
for flags in -O0 -O2; do
    echo "set(CMAKE_CXX_FLAGS_RELEASE $flags)" > "$root/flags.cmake"
    prepare "toolchain$flags" miss
    [[ -z $native_cache ]] || fail "toolchain selected a cache"
    publish
done

unset CMAKE_TOOLCHAIN_FILE
mkdir -p "$root/headers-A" "$root/headers-B"
printf '#define FIXTURE_MODE 1\n' > "$root/headers-A/release-config.h"
printf '#define FIXTURE_MODE 2\n' > "$root/headers-B/release-config.h"
(
    export CPATH=$root/headers-A
    prepare header-path miss
    [[ -z $native_cache ]] || fail "header search path selected a cache"
    export CXXFLAGS='-include release-config.h'
    prepare forced-a miss
    [[ -z $native_cache ]] || fail "forced header selected a cache"
    export CPATH=$root/headers-B
    prepare forced-b miss
    [[ -z $native_cache ]] || fail "changed header search path selected a cache"
    printf '#define FIXTURE_MODE 3\n' > "$CPATH/release-config.h"
    prepare forced-edit miss
    [[ -z $native_cache ]] || fail "edited forced header selected a cache"
)
(
    export CMAKE_CXX_COMPILER_LAUNCHER=$root/launcher
    prepare launcher miss
    [[ -z $native_cache ]] || fail "compiler launcher selected a cache"
)

export HGL_RELEASE_SOURCE_FMT=$root/current
rm "$root/B/doc-link"
# Staging adds owner-write permission, so changing 0444 to 0644 alone
# would reuse the earlier public fixture's staged snapshot.
chmod 0644 "$root/B/LICENSE"
printf '%s' 'umask fixture' > "$root/B/LICENSE"
(
    umask 077
    prepare private-mask miss
    publish
)
prepare public-mask miss
publish
prepare public-mask-hit hit
publish

mode() {
    if [[ $(uname -s) == Darwin ]]; then
        stat -f '%Lp' "$1"
    else
        stat -c '%a' "$1"
    fi
}
for tree in release debug/libexec/hgraph-debug; do
    notice="$tree/licenses/fmt"
    for path in "$notice" "$notice/LICENSE"; do
        [[ $(mode "$root/public-mask/$path") == "$(mode "$root/public-mask-hit/$path")" ]] ||
            fail "warm and cold notice modes differ for $path"
        [[ $(mode "$root/private-mask/$path") != "$(mode "$root/public-mask/$path")" ]] ||
            fail "private and public notice modes match for $path"
    done
done
