#!/bin/bash
# Cargo builds the runner together with all the other workspace binaries.
set -euo pipefail
artifacts=$(mktemp "${TMPDIR:-/tmp}/hgl-tests.XXXXXXXX")
trap 'rm -f "$artifacts"' EXIT
export CARGO_PROFILE_DEV_OPT_LEVEL=${CARGO_PROFILE_DEV_OPT_LEVEL:-1}
# Apply the same grant to compilation, ordinary harnesses and doctests.
jobs=
for limit in "${CARGO_BUILD_JOBS:-}" "${RUST_TEST_THREADS:-}"; do
    [[ -n $limit ]] || continue
    [[ $limit =~ ^[1-9][0-9]*$ ]] || { echo 'expected a positive job count' >&2; exit 2; }
    if [[ -z $jobs || $limit -lt $jobs ]]; then jobs=$limit; fi
done
if [[ -n $jobs ]]; then export CARGO_BUILD_JOBS=$jobs RUST_TEST_THREADS=$jobs; fi
case " $* " in
    *" --message-format=json "*) cargo test --workspace --no-run "$@" | tee "$artifacts" ;;
    *) cargo test --workspace --no-run --message-format=json-render-diagnostics "$@" > "$artifacts" ;;
esac
# Cargo resolves target directories, profiles and command-line overrides.
runner=$(jq -ner 'first(inputs | select(.reason == "compiler-artifact" and
    .target.name == "hgl_build_tool" and .target.kind == ["bin"] and
    .profile.test == false and .executable) | .executable)' "$artifacts")
# Keep the manifest open while unlinking it. TERM to this PID now reaches Rust.
exec < "$artifacts"
rm -f "$artifacts"
trap - EXIT
exec "$runner" test-workspace -- "$@"
