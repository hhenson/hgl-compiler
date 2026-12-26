#!/usr/bin/env bash
# Checks scripts/compare-emit.sh with stand-in `hgl` binaries, not the compiler,
# under /bin/bash: on macOS that is bash 3.2, which must stay supported. Covers a
# matching pair, a differing output, a differing exit status, equal failures, an
# empty group, usage errors, and names with spaces and newlines in a path that
# has spaces. Run from the repository's root, with no submodules needed:
#
#   /bin/bash scripts/check-compare-emit.sh
set -euo pipefail

repo=$(pwd)
compare=$repo/scripts/compare-emit.sh
scratch=$(mktemp -d "${TMPDIR:-/tmp}/check-compare-emit.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
# Absolute, so the stand-ins still resolve where a check changes directory,
# with a relative TMPDIR too.
scratch=$(cd -- "$scratch" && pwd)

ok() { echo "ok: $*"; }
fails() { echo "FAILED: $*" >&2; exit 1; }

# Stand-in for `hgl emit --out DIR FILE`. The binary named new-hgl differs from
# base-hgl for a name with "changed", or one ending in "flip" (a suffix, so a
# name with a trailing newline does not match), and exits 3 for "fails", and 1
# for "rejected" in both. Rules match the last path component only, never a
# parent directory. The wrote line is the one the diff filter ignores.
make_hgl() {
  cat > "$1" <<'STAND_IN'
#!/bin/sh
[ "$1" = emit ] && [ "$2" = --out ] || { echo "stand-in: unexpected arguments" >&2; exit 2; }
out=$3 file=$4
name=${file##*/}
mkdir -p "$out"
case ${0##*/} in new-hgl) variant=new ;; *) variant=base ;; esac
printf 'emitted %s\n' "$file" > "$out/main.cpp"
printf 'wrote 1 file for program to %s\n' "$out"
case $variant:$name in new:*changed*) printf 'changed\n' >> "$out/main.cpp" ;; esac
case $variant:$name in new:*flip) printf 'flipped\n' >> "$out/main.cpp" ;; esac
case $variant:$name in
  new:*fails*) exit 3 ;;
  *:*rejected*) exit 1 ;;
esac
exit 0
STAND_IN
  chmod +x "$1"
}
base_hgl=$scratch/base-hgl
new_hgl=$scratch/new-hgl
make_hgl "$base_hgl"
make_hgl "$new_hgl"

# Set root and build the tree compare-emit.sh walks. Eight programs: four core tests
# (one name with a newline), one crate fixture, two example directories and the
# core directory.
tree() {
  root=$scratch/$1
  mkdir -p "$root/spec/hgl_core/tests/sub dir" "$root/spec/hgl_core/hgl" \
    "$root/crates/one/fixtures" "$root/examples/first" "$root/examples/second case"
  printf 'x\n' > "$root/spec/hgl_core/tests/plain.hgl"
  printf 'x\n' > "$root/spec/hgl_core/tests/with space.hgl"
  printf 'x\n' > "$root/spec/hgl_core/tests/sub dir/nested.hgl"
  printf 'x\n' > "$root/spec/hgl_core/tests/line
break.hgl"
  printf 'x\n' > "$root/crates/one/fixtures/fixture.hgl"
  printf 'x\n' > "$root/examples/first/main.hgl"
  printf 'x\n' > "$root/examples/second case/main.hgl"
  printf 'x\n' > "$root/spec/hgl_core/hgl/core.hgl"
}

# Runs compare-emit.sh under /bin/bash from ROOT with the arguments given after
# it; sets got_status and got_out (stdout and stderr).
run_compare() {
  local root=$1
  shift
  got_status=0
  got_out=$(cd "$root" && /bin/bash "$compare" "$@" 2>&1) || got_status=$?
}

compare_pair() { run_compare "$root" "$base_hgl" "$new_hgl" "$scratch/out-$1"; }
expect_output() { [[ $got_out == *"$1"* ]] || fails "$2: $got_out"; }

# 1. A matching pair passes, from a root whose path has a space.
tree "repo with space"
compare_pair match
[ "$got_status" -eq 0 ] || fails "a matching pair exits $got_status: $got_out"
expect_output "programs compared: 8 (core tests: 4, crate fixtures: 1, examples: 2, core: 1); files compared: 16; diff exit 0" \
  "matching pair summary"
ok "a matching pair passes with eight programs counted, the newline name as one"

# 2. A differing output fails and names the program.
tree "changed"
printf 'x\n' > "$root/spec/hgl_core/tests/sub dir/changed nested.hgl"
compare_pair changed
[ "$got_status" -eq 1 ] || fails "a differing output exits $got_status, not 1: $got_out"
expect_output "changed nested" "the differing program is not named"
expect_output "diff exit 1" "the summary does not report diff exit 1"
ok "a differing output fails and names the program"

# 3. A differing exit status fails, though the output is the same.
tree "status"
printf 'x\n' > "$root/crates/one/fixtures/fails.hgl"
compare_pair status
[ "$got_status" -eq 1 ] || fails "a differing exit status exits $got_status, not 1: $got_out"
expect_output "> exit 3" "the exit status difference is not shown"
ok "a differing exit status fails"

# 4. The same failing exit on both sides is not a difference.
tree "rejected"
printf 'x\n' > "$root/crates/one/fixtures/rejected.hgl"
compare_pair rejected
[ "$got_status" -eq 0 ] || fails "equal failures exit $got_status: $got_out"
ok "equal non-zero exits on both sides pass"

# 5. A group with no program fails.
tree "empty"
rm -rf -- "$root/crates"
compare_pair empty
[ "$got_status" -eq 1 ] || fails "an empty group exits $got_status, not 1: $got_out"
expect_output "group 'crates fixtures' matched 0 programs" "the empty group is not named"
ok "an empty group fails and is named"

# 6. Two example directories whose names differ only by a trailing newline keep
# their own output. "flip" differs between the binaries, and the sibling that
# sorts after it would overwrite the difference if both shared an output name.
tree "newline-dir"
mkdir -- "$root/examples/flip"
mkdir -- "$root/examples/flip
"
compare_pair newline
[ "$got_status" -eq 1 ] || fails "a difference hidden by a trailing newline exits $got_status, not 1: $got_out"
expect_output "examples: 4" "the two example directories are not both counted"
expect_output "dir_examples_flip" "the differing example is not named"
ok "a trailing newline does not merge two example outputs"

# 7. Usage and binary errors exit 2.
tree "usage"
run_compare "$root" "$base_hgl" "$new_hgl"
[ "$got_status" -eq 2 ] || fails "wrong argument count exits $got_status, not 2"
expect_output "usage:" "no usage line"
printf 'not a program\n' > "$scratch/not-executable"
run_compare "$root" "$scratch/not-executable" "$new_hgl" "$scratch/out-usage"
[ "$got_status" -eq 2 ] || fails "a non-executable binary exits $got_status, not 2"
expect_output "binary is not executable" "no binary message"
ok "usage and a non-executable binary exit 2"
