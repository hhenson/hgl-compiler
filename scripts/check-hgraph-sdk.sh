#!/usr/bin/env bash
# Run SDK cases concurrently while dividing a budget of Ninja jobs.
# The SDK's environment is the same one that hgl test reads.
set -euo pipefail

if (( $# < 2 )) || [[ ! $1 =~ ^[1-9][0-9]*$ || ! $2 =~ ^[1-9][0-9]*$ ]] || (( $2 > $1 )); then
    echo "usage: check-hgraph-sdk.sh JOBS CASES [--full] [cargo options]" >&2
    echo "JOBS and CASES must be positive, and CASES must fit within JOBS." >&2
    exit 2
fi
jobs=$1
cases=$2
shift 2
export CMAKE_BUILD_PARALLEL_LEVEL=$((jobs / cases))

# Nightly and sanitizer runs exercise every SDK test. For the plain
# gate, use exact names so a filter cannot pick up unrelated cases.
tests=(--ignored --test-threads="$cases")
if [[ ${1:-} == --full ]]; then
    shift
elif [[ ${HGL_CPP_FLAGS:-} != *-fsanitize=* ]]; then
    tests+=(--exact)
    while IFS= read -r name; do
        tests+=("$name")
    done < crates/hgl_cli/tests/hgraph/gate.txt
fi
exec cargo test --locked -p hgl_cli --test hgraph "$@" -- "${tests[@]}"
