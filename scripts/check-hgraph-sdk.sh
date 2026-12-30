#!/usr/bin/env bash
# Run ignored SDK cases with fixed libtest threads and native jobs per case.
set -euo pipefail
jobs=${1:?expected JOBS CASES [--gate|--integration|--full [--part I/N]] [--packed PROGRAM|Cargo options]}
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
case "${1:-}" in
    --gate|--gate-runtime|--gate-rest|--integration|--full|--remaining-fixtures|--remaining-tests|--remaining-documents)
        mode=$1; shift ;;
esac
part=
if [[ ${1:-} = --part ]]; then
    part=${2:-}
    [[ $mode = --full && $part =~ ^([1-9][0-9]{0,3})/([1-9][0-9]{0,3})$ && ${BASH_REMATCH[1]} -le ${BASH_REMATCH[2]} ]] ||
        { echo 'SDK needs --full and 1 <= I <= N for --part I/N' >&2; exit 2; }
    shift 2
fi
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

ticks_per_second=$(getconf CLK_TCK)
if [[ ! $ticks_per_second =~ ^[1-9][0-9]*$ ]]; then
    echo 'SDK needs a positive host CLK_TCK' >&2
    exit 2
fi
poll_interval=$(LC_ALL=C awk -v ticks="$ticks_per_second" 'BEGIN { printf "%.9f", 1 / ticks }')

# Each job gets a process group. A regular log file can be read after the
# group exits even if the worker dies before it opens stdout.
set -m
worker=
worker_log=
stop=0
drain_group() {
    if kill "-$1" -- "-$worker" 2>/dev/null; then
        # Let native tools stop before killing any that ignored the signal.
        sleep 5
        kill -KILL -- "-$worker" 2>/dev/null || :
    fi
    wait "$worker" 2>/dev/null || :
    # Waiting for the leader and delivering KILL do not wait for its descendants.
    while kill -0 -- "-$worker" 2>/dev/null; do
        kill -KILL -- "-$worker" 2>/dev/null || :
        sleep "$poll_interval"
    done
}

cancel() {
    stop=$1
    if [[ -n $worker ]]; then
        trap '' TERM INT
        drain_group "$((stop - 128))"
        cat "$worker_log" || :
        if [[ -d $results/cases ]]; then
            for case_log in "$results"/cases/*.log; do
                if [[ -f $case_log ]]; then cat "$case_log" || :; fi
            done
        fi
        exit "$stop"
    fi
}
trap 'cancel 143' TERM
trap 'cancel 130' INT

run_logged() {
    local log=$1 status=0 logged=0
    shift
    [[ $stop -eq 0 ]] || return "$stop"
    worker_log=$log
    : > "$log"
    (
        cd "$cwd" || exit
        if [[ ${1:-} = --timed-cases ]]; then
            shift
            timed_cases "$@"
        else
            exec "${command[@]}" "$@"
        fi
    ) > "$log" &
    worker=$!
    if [[ $stop -ne 0 ]]; then cancel "$stop"; fi
    wait "$worker" || status=$?
    drain_group 15
    worker=
    cat "$log" || logged=$?
    [[ $stop -eq 0 ]] || return "$stop"
    if [[ $status -ne 0 ]]; then return "$status"; fi
    return "$logged"
}

# With one test thread a child's output can split or join onto libtest's
# "ok". Require the prefix, successful exit, summary and exact names.
check_run() {
    local log=$1 threads=$2
    shift 2
    CMAKE_BUILD_PARALLEL_LEVEL=$((jobs / threads)) run_logged "$log" \
        --ignored --format=pretty --color=never --test-threads="$threads" "$@" || return $?
    check_log "$log" "$threads"
}

check_log() {
    local log=$1 threads=$2
    awk -v threads="$threads" '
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
    ' "$log" >> "$results/passed" || { echo 'SDK harness did not report a complete passing run' >&2; return 1; }
}

# Run exact filters in independent processes so each case has a wall time.
# Leave job control to run_logged: the workers share its cancellable group.
timed_cases() {
    set +m
    local lane index status=0 pid name log
    local names=("$@") workers=()
    local TIMEFORMAT='%3R'
    for ((lane = 0; lane < cases; lane++)); do
        (
            for ((index = lane; index < ${#names[@]}; index += cases)); do
                name=${names[index]}
                log=$results/cases/$name.log
                { time "${command[@]}" --ignored --format=pretty --color=never \
                    --test-threads=1 --exact -- "$name" > "$log" 2>&1; } \
                    2> "$results/cases/$name.seconds" || status=1
            done
            exit "$status"
        ) &
        workers+=("$!")
    done
    for pid in "${workers[@]}"; do wait "$pid" || status=1; done
    return "$status"
}

if [[ $mode = --remaining-* ]]; then
    remaining=${gate%/*}/remaining.txt
    [[ -s $remaining ]] || { echo 'missing or empty SDK remaining list' >&2; exit 1; }
    case "$mode" in
        --remaining-fixtures) awk '/^fixtures::/' "$remaining" ;;
        --remaining-documents) awk '/^documents::/' "$remaining" ;;
        --remaining-tests) awk '!/^(documents|fixtures)::/' "$remaining" ;;
    esac | LC_ALL=C sort > "$results/expected"
    [[ -s $results/expected ]] || { echo "no SDK cases for $mode" >&2; exit 1; }
    LC_ALL=C sort -cu "$results/expected"
    names=()
    while IFS= read -r name; do names+=("$name"); done < "$results/expected"
    mkdir "$results/cases"
    status=0
    run_logged "$results/log" --timed-cases "${names[@]}" || status=$?
    for name in "${names[@]}"; do
        printf '     Running %s\n' "$name"
        cat "$results/cases/$name.log"
        check_log "$results/cases/$name.log" 1 || status=1
        printf '%s %s\n' "$(cat "$results/cases/$name.seconds")" "$name" >> "$results/times"
    done
    printf '\nSlowest SDK cases (%s, wall seconds)\n' "$mode"
    LC_ALL=C sort -nr "$results/times" | sed -n '1,10p'
    [[ $status -eq 0 ]] || exit "$status"
elif [[ $mode = --integration ]]; then
    integration=${gate%/*}/integration.txt
    [[ -s $integration ]] || { echo 'missing or empty SDK integration list' >&2; exit 1; }
    LC_ALL=C sort "$integration" > "$results/expected"
    LC_ALL=C sort -cu "$results/expected"
    # Finish reading the list before spawning workers that inherit stdin.
    names=()
    while IFS= read -r name; do names+=("$name"); done < "$results/expected"
    status=0
    # Each case gets the entire native job grant and its own elapsed time.
    for name in "${names[@]}"; do
        check_run "$results/log" 1 --exact -- "$name" || {
            failure=$?
            [[ $stop -eq 0 ]] || exit "$stop"
            if [[ $status -eq 0 ]]; then status=$failure; fi
        }
    done
    [[ $status -eq 0 ]] || exit "$status"
elif [[ $mode != --full ]]; then
    # Exact filters do not order libtest. Run the independent runtime
    # builds as a separate batch, even with only one test thread (#3812).
    runtime=${gate%/*}/runtime.txt
    [[ -s $gate && -s $runtime ]] || { echo 'missing or empty SDK gate or runtime list' >&2; exit 1; }
    LC_ALL=C sort "$gate" > "$results/expected"
    LC_ALL=C sort "$runtime" > "$results/first"
    LC_ALL=C sort -cu "$results/expected"
    LC_ALL=C sort -cu "$results/first"
    LC_ALL=C comm -13 "$results/expected" "$results/first" > "$results/unknown"
    [[ ! -s $results/unknown ]] || { echo 'runtime cases must belong to the SDK gate' >&2; exit 1; }
    LC_ALL=C comm -23 "$results/expected" "$results/first" > "$results/rest"
    status=0
    # A packed retry can start either batch with just the two tracked lists.
    batches=(first rest)
    case "$mode" in
        --gate-runtime) batches=(first) ;;
        --gate-rest) batches=(rest) ;;
    esac
    if [[ $mode != --gate ]]; then
        cp "$results/${batches[0]}" "$results/expected"
    fi
    for batch in "${batches[@]}"; do
        [[ -s $results/$batch ]] || continue
        names=()
        while IFS= read -r name; do names+=("$name"); done < "$results/$batch"
        threads=$cases
        if [[ $batch = first && ${#names[@]} -lt $threads ]]; then threads=${#names[@]}; fi
        check_run "$results/$batch.log" "$threads" --exact -- "${names[@]}" || {
            failure=$?
            [[ $stop -eq 0 ]] || exit "$stop"
            if [[ $status -eq 0 ]]; then status=$failure; fi
        }
    done
    [[ $status -eq 0 ]] || exit "$status"
else
    # Libtest ORs its filters. An empty substring lists every ignored test,
    # even if Cargo forwarded a positional filter.
    run_logged "$results/list" --list --ignored --format=terse --color=never ""
    sed -n 's/: test$//p' "$results/list" | LC_ALL=C sort > "$results/expected"
    [[ -s $results/expected ]] || { echo 'no SDK cases selected' >&2; exit 1; }
    LC_ALL=C sort -cu "$results/expected"
    if [[ -z $part ]]; then
        check_run "$results/log" "$cases"
    else
        # Every N-th name: the parts together hold each case once.
        awk -v part="${part%/*}" -v parts="${part#*/}" 'NR % parts == part % parts' "$results/expected" > "$results/part"
        mv "$results/part" "$results/expected"
        [[ -s $results/expected ]] || { echo 'no SDK cases in this part' >&2; exit 1; }
        names=()
        while IFS= read -r name; do names+=("$name"); done < "$results/expected"
        check_run "$results/log" "$cases" --exact -- "${names[@]}"
    fi
fi
LC_ALL=C sort "$results/passed" > "$results/sorted"
diff -u "$results/expected" "$results/sorted"
