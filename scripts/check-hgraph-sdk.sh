#!/usr/bin/env bash
# Run SDK cases concurrently while dividing a budget of Ninja jobs.
# The SDK's environment is the same one that hgl test reads.
set -euo pipefail

if (( $# < 2 )) || [[ ! $1 =~ ^[1-9][0-9]*$ || ! $2 =~ ^[1-9][0-9]*$ ]] || (( $2 > $1 )); then
    echo "usage: check-hgraph-sdk.sh JOBS CASES [--gate|--full] [cargo options]" >&2
    echo "JOBS and CASES must be positive, and CASES must fit within JOBS." >&2
    exit 2
fi
jobs=$1
cases=$2
shift 2
export CMAKE_BUILD_PARALLEL_LEVEL=$((jobs / cases))

# A recipe can select the gate independently of sanitizer flags. Existing
# callers still get the full sanitized suite and the plain gate by default.
selection=--gate
if [[ ${1:-} == --gate || ${1:-} == --full ]]; then
    selection=$1
    shift
elif [[ ${HGL_CPP_FLAGS:-} == *-fsanitize=* ]]; then
    selection=--full
fi
tests=(--ignored --test-threads="$cases")
if [[ $selection == --gate ]]; then
    tests+=(--exact)
    while IFS= read -r name; do
        tests+=("$name")
    done < crates/hgl_cli/tests/hgraph/gate.txt
fi
exec cargo test --locked -p hgl_cli --test hgraph "$@" -- "${tests[@]}"
