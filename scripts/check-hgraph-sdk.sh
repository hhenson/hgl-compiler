#!/usr/bin/env bash
# Run ignored SDK cases with fixed libtest threads and native jobs per case.
set -euo pipefail
jobs=${1:?expected JOBS CASES [--gate|--full] [--packed PROGRAM|Cargo options]}
cases=${2:?expected CASES}
shift 2
if [[ ! $jobs =~ ^[1-9][0-9]*$ || ! $cases =~ ^[1-9][0-9]*$ || $cases -gt $jobs ]]; then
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

if [[ ${1:-} = --packed ]]; then
    [[ $# -eq 2 ]] || { echo 'expected --packed PROGRAM' >&2; exit 2; }
    program=$2
    [[ $program = /* ]] || program=$PWD/$program
    cwd=crates/hgl_cli
    command=("$program")
    printf '     Running tests/hgraph.rs (%s)\n' "$program"
else
    cwd=.
    command=(cargo test --locked -p hgl_cli --test hgraph "$@" --)
fi

# Each job gets a process group. The logger is outside the command's
# group so it can finish writing after the native children are stopped.
set -m
worker=
stop=0
drain_group() {
    if kill "-$1" -- "-$worker" 2>/dev/null; then
        # Let native tools stop before killing any that ignored the signal.
        sleep 5
        kill -KILL -- "-$worker" 2>/dev/null || :
    fi
}

cancel() {
    stop=$1
    if [[ -n $worker ]]; then
        trap '' TERM INT
        drain_group "$((stop - 128))"
        wait "$worker" 2>/dev/null || :
        wait "$logger" 2>/dev/null || :
        exit "$stop"
    fi
}
trap 'cancel 143' TERM
trap 'cancel 130' INT

run_logged() {
    local log=$1 pipe=$1.pipe status=0 logged=0
    shift
    [[ $stop -eq 0 ]] || return "$stop"
    mkfifo "$pipe"
    tee "$log" < "$pipe" &
    logger=$!
    (
        cd "$cwd" && exec "${command[@]}" "$@"
    ) > "$pipe" &
    worker=$!
    if [[ $stop -ne 0 ]]; then cancel "$stop"; fi
    # A descendant can hold the pipe open after the harness exits.
    wait "$worker" || status=$?
    drain_group 15
    worker=
    wait "$logger" || logged=$?
    [[ $stop -eq 0 ]] || return "$stop"
    if [[ $status -ne 0 ]]; then return "$status"; fi
    return "$logged"
}

status=0
logs=("$results/log")
args=(--ignored --format=pretty --color=never)
filters=(--test-threads="$cases")
if [[ $mode = --gate ]]; then
    [[ -s $gate ]] || { echo "missing or empty SDK gate list: $gate" >&2; exit 1; }
    LC_ALL=C sort "$gate" > "$results/expected"
    LC_ALL=C sort -cu "$results/expected"
    names=()
    while IFS= read -r name || [[ -n $name ]]; do
        names+=("$name")
    done < "$gate"
    # The first four cases build independent runtimes (shared, debug,
    # private cache and standalone CMake). Give those builds the whole
    # budget before the other cases queue on the shared cache lock (#3812).
    if [[ $cases -gt 4 && ${#names[@]} -gt 4 ]]; then
        logs+=("$results/runtime")
        CMAKE_BUILD_PARALLEL_LEVEL=$((jobs / 4)) run_logged "$results/runtime" \
            "${args[@]}" --test-threads=4 --exact -- "${names[@]:0:4}" || status=$?
        names=("${names[@]:4}")
    fi
    filters+=(--exact -- "${names[@]}")
else
    # Libtest ORs its filters. An empty substring lists every ignored test,
    # even if Cargo forwarded a positional filter.
    run_logged "$results/list" --list --ignored --format=terse --color=never ""
    sed -n 's/: test$//p' "$results/list" | LC_ALL=C sort > "$results/expected"
fi
[[ -s $results/expected ]] || { echo 'no SDK cases selected' >&2; exit 1; }

run_logged "$results/log" "${args[@]}" "${filters[@]}" || status=$?
[[ $status -eq 0 ]] || exit "$status"

# With one test thread libtest prints the case's prefix before running it.
# Child output can split the result or join onto its "ok". Use the prefix
# with a successful exit, summary, and exact match to the expected names.
for log in "${logs[@]}"; do
    awk -v threads="$cases" '
    /^test result: ok\. [0-9]+ passed; 0 failed;/ {
        summaries++
        total = $4
        next
    }
    /^test [^ ]+ \.\.\. / && (threads == 1 || / \.\.\. ok$/) {
        print $2
        passed++
    }
    END { if (summaries != 1 || !passed || total != passed) exit 1 }
' "$log" >> "$results/passed" || { echo 'SDK harness did not report a complete passing run' >&2; exit 1; }
done
LC_ALL=C sort "$results/passed" > "$results/sorted"
diff -u "$results/expected" "$results/sorted"
