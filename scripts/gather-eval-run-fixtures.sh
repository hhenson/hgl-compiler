#!/usr/bin/env bash
# Write the checked-in list of the compiler's `.hgl` files that hold `eval`
# or `run` (hgl-compiler#1261): crates/hgl_hgraph/ci/eval_run_fixtures.txt.
#
# The list's test reads the tree; with HGL_UPDATE_FIXTURE_LIST it writes the
# list instead of checking it. A file new to the list is written with an
# empty kind and reason, which the check rejects until the change gives
# them. On an unchanged tree this command changes nothing.
set -euo pipefail

cd -- "$(dirname -- "$0")/.."
export HGL_UPDATE_FIXTURE_LIST=1
exec cargo test --locked -p hgl_hgraph --test fixture_list -- --exact eval_run_fixtures_are_on_the_list
