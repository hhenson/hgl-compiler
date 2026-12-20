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
# Exits 0 where every file is the same and every group has at least one
# program. Wrap it in a memory cap if wanted.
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

emit_all() {
  local hgl=$1 dir=$2 n=0 f d name exit_code
  rm -rf "$dir"
  mkdir -p "$dir"
  for f in "${file_programs[@]}"; do
    # Pattern substitution, not $(...): command substitution would strip
    # trailing newlines, so two names could share one output directory.
    d="$dir/${f//\//_}"
    "$hgl" emit --out "$d" "$src/$f" > "$d.log" 2>&1
    exit_code=$?
    printf 'exit %d\n' "$exit_code" >> "$d.log"
    n=$((n + 1))
  done
  for f in "${dir_programs[@]}"; do
    name=${f%/}
    d="$dir/dir_${name//\//_}"
    "$hgl" emit --out "$d" "$src/$f" > "$d.log" 2>&1
    exit_code=$?
    printf 'exit %d\n' "$exit_code" >> "$d.log"
    n=$((n + 1))
  done
  echo "$n programs emitted with $hgl"
}

emit_all "$base" "$out/base"
emit_all "$new" "$out/new"
diff -r -I '^wrote [0-9][0-9]* files* for [^ ]* to ' "$out/base" "$out/new"
status=$?
programs=$(( ${#file_programs[@]} + ${#dir_programs[@]} ))
files=$(find "$out/base" -type f -print0 | tr -cd '\0' | wc -c | tr -d ' ')
echo "programs compared: $programs (core tests: ${#core_tests[@]}, crate fixtures: ${#crate_fixtures[@]}, examples: ${#example_dirs[@]}, core: ${#core_dirs[@]}); files compared: $files; diff exit $status"
exit "$status"
