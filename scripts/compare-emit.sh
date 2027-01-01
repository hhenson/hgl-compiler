#!/usr/bin/env bash
# Compares the C++ two `hgl` binaries write (#1253, #1042): every `.hgl`
# test under `spec/hgl_core/tests/`, every `.hgl` fixture under `crates/`,
# each directory under `examples/`, and core (`spec/hgl_core/hgl`),
# emitted with each binary, then `diff -r`, ignoring the line that names
# the output directory. Each program's `hgl emit` output and exit status
# are compared too, so diagnostics count. Run from the repository's root
# with the spec submodules checked out:
#
#   scripts/compare-emit.sh BASE_HGL NEW_HGL OUT_DIR
#
# It emits HGL_EMIT_JOBS programs at a time, by default one for each processor
# and at most 16. Each program has its own output directory, in `files` of
# OUT_DIR/base and OUT_DIR/new, and its own log, in `logs` beside it.
#
# Exits 0 where every file is the same and every group has at least one
# program. Wrap it in a memory cap if wanted: more programs at a time need more.
set -uo pipefail

if [ "$#" -ne 3 ]; then
  echo "usage: $0 BASE_HGL NEW_HGL OUT_DIR" >&2
  exit 2
fi

base=$1
new=$2
out=$3
src=$(pwd)

for bin in "$base" "$new"; do
  if [ ! -x "$bin" ]; then
    echo "compare-emit: binary is not executable: $bin" >&2
    exit 2
  fi
done

jobs=${HGL_EMIT_JOBS:-}
if [ -z "$jobs" ]; then
  jobs=$(getconf _NPROCESSORS_ONLN 2>/dev/null) || jobs=1
  case $jobs in '' | *[!0-9]* | 0) jobs=1 ;; esac
  if [ "$jobs" -gt 16 ]; then jobs=16; fi
fi
# `xargs -P 0` would be as many as it can start, so 0 is refused too.
case $jobs in
  *[!0-9]* | 0*)
    echo "compare-emit: HGL_EMIT_JOBS is not a number from 1: $jobs" >&2
    exit 2
    ;;
esac

require_nonempty() {
  local group=$1 count=$2
  if [ "$count" -eq 0 ]; then
    echo "compare-emit: group '$group' matched 0 programs" >&2
    exit 1
  fi
}

# Lists are read NUL-separated (`find -print0`), so a name with spaces or a
# newline stays one entry. `while read` rather than `mapfile`: macOS's
# /bin/bash is 3.2, and this must run there as well as on bash 4+.
core_tests=()
if [ -d spec/hgl_core/tests ]; then
  while IFS= read -r -d '' f; do core_tests+=("$f"); done \
    < <(find spec/hgl_core/tests -type f -name '*.hgl' -print0 | sort -z)
fi
require_nonempty "spec/hgl_core/tests" "${#core_tests[@]}"

crate_fixtures=()
if [ -d crates ]; then
  while IFS= read -r -d '' f; do crate_fixtures+=("$f"); done \
    < <(find crates -type f -name '*.hgl' -path '*fixtures*' -print0 | sort -z)
fi
require_nonempty "crates fixtures" "${#crate_fixtures[@]}"

example_dirs=()
if [ -d examples ]; then
  while IFS= read -r -d '' f; do example_dirs+=("$f"); done \
    < <(find examples -mindepth 1 -maxdepth 1 -type d -print0 | sort -z)
fi
require_nonempty "examples" "${#example_dirs[@]}"

core_dirs=()
if [ -d spec/hgl_core/hgl ] && [ -n "$(find spec/hgl_core/hgl -type f -name '*.hgl' -print -quit)" ]; then
  core_dirs=("spec/hgl_core/hgl")
fi
require_nonempty "spec/hgl_core/hgl" "${#core_dirs[@]}"

file_programs=("${core_tests[@]}" "${crate_fixtures[@]}")
dir_programs=("${example_dirs[@]}" "${core_dirs[@]}")

# One program, in a shell of its own that `xargs` starts with the arguments
# HGL DIR SRC PREFIX PROGRAM. Its text is passed with `-c`: bash versions
# export functions under different names, and "$BASH" need not be PATH's bash.
# Logs have a folder of their own: an example may be named like another's log.
# `set -C` refuses a log that is already there, so two programs whose names
# give the same output directory are an error and never mix their output.
# shellcheck disable=SC2016 # expanded by the shell that runs it
emit_one='
  # Pattern substitution, not $(...): command substitution would strip
  # trailing newlines, so two names could share one output directory.
  name=$4${5//\//_}
  log=$2/logs/$name.log
  set -C
  : > "$log" || exit 1
  "$1" emit --out "$2/files/$name" "$3/$5" >> "$log" 2>&1
  # A line of its own, also after output that does not end its last line.
  printf "\nexit %d\n" "$?" >> "$log"
'

# Emits the programs named after HGL DIR PREFIX, $jobs at a time. The program
# is the last argument (`-n 1`) and not `-I {}`, which macOS's xargs leaves
# unreplaced in an argument that would grow past 255 bytes.
emit_group() {
  local hgl=$1 dir=$2 prefix=$3
  shift 3
  printf '%s\0' "$@" \
    | xargs -0 -n 1 -P "$jobs" "$BASH" -c "$emit_one" emit_one "$hgl" "$dir" "$src" "$prefix"
}

emit_all() {
  local hgl=$1 dir=$2
  rm -rf "$dir"
  mkdir -p "$dir/files" "$dir/logs"
  # A program that `hgl` refuses is in its log. A failure here is one that left
  # no log, on both sides perhaps, which the diff would not show.
  if ! emit_group "$hgl" "$dir" "" "${file_programs[@]}" \
    || ! emit_group "$hgl" "$dir" dir_ "${dir_programs[@]}"; then
    echo "compare-emit: not every program was emitted and logged with $hgl" >&2
    exit 1
  fi
  echo "$(( ${#file_programs[@]} + ${#dir_programs[@]} )) programs emitted with $hgl"
}

emit_all "$base" "$out/base"
emit_all "$new" "$out/new"
diff -r -I '^wrote [0-9][0-9]* files* for [^ ]* to ' "$out/base" "$out/new"
status=$?
programs=$(( ${#file_programs[@]} + ${#dir_programs[@]} ))
files=$(find "$out/base" -type f -print0 | tr -cd '\0' | wc -c | tr -d ' ')
echo "programs compared: $programs (core tests: ${#core_tests[@]}, crate fixtures: ${#crate_fixtures[@]}, examples: ${#example_dirs[@]}, core: ${#core_dirs[@]}); files compared: $files; diff exit $status"
exit "$status"
