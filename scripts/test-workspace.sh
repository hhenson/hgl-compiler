#!/bin/bash
# Cargo builds the runner together with all the other workspace binaries.
set -euo pipefail
artifacts=$(mktemp "${TMPDIR:-/tmp}/hgl-tests.XXXXXXXX")
trap 'rm -f "$artifacts"' EXIT
export CARGO_PROFILE_DEV_OPT_LEVEL=${CARGO_PROFILE_DEV_OPT_LEVEL:-1}
case " $* " in
    *" --message-format=json "*) cargo test --workspace --no-run "$@" | tee "$artifacts" ;;
    *) cargo test --workspace --no-run --message-format=json-render-diagnostics "$@" > "$artifacts" ;;
esac
"${CARGO_TARGET_DIR:-target}/debug/hgl_build_tool" test-workspace -- "$@" < "$artifacts"
