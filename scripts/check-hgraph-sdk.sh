#!/bin/sh
# Run ignored SDK cases with fixed libtest threads and native jobs per case.
set -eu
jobs=${1:?expected JOBS CASES [--gate|--full] [--packed PROGRAM|Cargo options]}
cases=${2:?expected CASES}
shift 2
case "$jobs:$cases" in *[!0-9:]*) echo 'SDK job counts must be integers' >&2; exit 2 ;; esac
if [ "$cases" -lt 1 ] || [ "$cases" -gt "$jobs" ]; then
    echo 'SDK needs 1 <= CASES <= JOBS' >&2
    exit 2
fi
unset MAKEFLAGS
export CMAKE_BUILD_PARALLEL_LEVEL=$((jobs / cases))

mode=--gate
case "${HGL_CPP_FLAGS:-}" in *-fsanitize=*) mode=--full ;; esac
case "${1:-}" in --gate|--full) mode=$1; shift ;; esac
gate=crates/hgl_cli/tests/hgraph/gate.txt
results=$(mktemp -d "${TMPDIR:-/tmp}/hgl-sdk.XXXXXXXX")
trap 'rm -rf "$results"' EXIT

if [ "${1:-}" = --packed ]; then
    [ "$#" -eq 2 ] || { echo 'expected --packed PROGRAM' >&2; exit 2; }
    program=$PWD/$2
    set --
else
    program=
    set -- cargo test --locked -p hgl_cli --test hgraph "$@" --
fi
set -- "$@" --ignored --test-threads="$cases" --format=pretty --color=never
if [ "$mode" = --gate ]; then
    [ -s "$gate" ] || { echo "missing or empty SDK gate list: $gate" >&2; exit 1; }
    LC_ALL=C sort "$gate" > "$results/expected"
    set -- "$@" --exact --
    while IFS= read -r name || [ -n "$name" ]; do
        set -- "$@" "$name"
    done < "$gate"
fi

# Keep streaming harness output and preserve a failed compiler or test exit.
tee_status=0
{
    status=0
    if [ -n "$program" ]; then
        (cd crates/hgl_cli && "$program" "$@") || status=$?
    else
        "$@" || status=$?
    fi
    echo "$status" > "$results/status"
} | tee "$results/log" || tee_status=$?
read -r status < "$results/status"
[ "$status" -eq 0 ] || exit "$status"
[ "$tee_status" -eq 0 ] || exit "$tee_status"

sed -n 's/^test \(.*\) \.\.\. ok$/\1/p' "$results/log" | LC_ALL=C sort > "$results/passed"
[ -s "$results/passed" ] || { echo 'no SDK cases passed' >&2; exit 1; }
if [ "$mode" = --gate ]; then
    diff -u "$results/expected" "$results/passed"
fi
