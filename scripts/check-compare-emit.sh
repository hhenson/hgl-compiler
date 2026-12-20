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

# The tree compare-emit.sh walks, under ROOT. Eight programs: four core tests
# (one name with a newline), one crate fixture, two example directories and the
# core directory.
tree() {
  mkdir -p "$1/spec/hgl_core/tests/sub dir" "$1/spec/hgl_core/hgl" \
    "$1/crates/one/fixtures" "$1/examples/first" "$1/examples/second case"
  printf 'x\n' > "$1/spec/hgl_core/tests/plain.hgl"
  printf 'x\n' > "$1/spec/hgl_core/tests/with space.hgl"
  printf 'x\n' > "$1/spec/hgl_core/tests/sub dir/nested.hgl"
  printf 'x\n' > "$1/spec/hgl_core/tests/line
break.hgl"
  printf 'x\n' > "$1/crates/one/fixtures/fixture.hgl"
  printf 'x\n' > "$1/examples/first/main.hgl"
  printf 'x\n' > "$1/examples/second case/main.hgl"
  printf 'x\n' > "$1/spec/hgl_core/hgl/core.hgl"
}

# Runs compare-emit.sh under /bin/bash from ROOT with the arguments given after
# it; sets got_status and got_out (stdout and stderr).
got_status=0
got_out=
run_compare() {
  local root=$1
  shift
  got_status=0
  got_out=$(cd "$root" && /bin/bash "$compare" "$@" 2>&1) || got_status=$?
}

# 1. A matching pair passes, from a root whose path has a space.
root="$scratch/repo with space"
tree "$root"
run_compare "$root" "$base_hgl" "$new_hgl" "$scratch/out-match"
[ "$got_status" -eq 0 ] || fails "a matching pair exits $got_status: $got_out"
case $got_out in
  *"programs compared: 8 (core tests: 4, crate fixtures: 1, examples: 2, core: 1); files compared: 16; diff exit 0"*) ;;
  *) fails "matching pair summary: $got_out" ;;
esac
ok "a matching pair passes with eight programs counted, the newline name as one"

# 2. A differing output fails and names the program.
root=$scratch/changed
tree "$root"
printf 'x\n' > "$root/spec/hgl_core/tests/sub dir/changed nested.hgl"
run_compare "$root" "$base_hgl" "$new_hgl" "$scratch/out-changed"
[ "$got_status" -eq 1 ] || fails "a differing output exits $got_status, not 1: $got_out"
case $got_out in *"changed nested"*) ;; *) fails "the differing program is not named: $got_out" ;; esac
case $got_out in *"diff exit 1"*) ;; *) fails "the summary does not report diff exit 1: $got_out" ;; esac
ok "a differing output fails and names the program"

# 3. A differing exit status fails, though the output is the same.
root=$scratch/status
tree "$root"
printf 'x\n' > "$root/crates/one/fixtures/fails.hgl"
run_compare "$root" "$base_hgl" "$new_hgl" "$scratch/out-status"
[ "$got_status" -eq 1 ] || fails "a differing exit status exits $got_status, not 1: $got_out"
case $got_out in *"> exit 3"*) ;; *) fails "the exit status difference is not shown: $got_out" ;; esac
ok "a differing exit status fails"

# 4. The same failing exit on both sides is not a difference.
root=$scratch/rejected
tree "$root"
printf 'x\n' > "$root/crates/one/fixtures/rejected.hgl"
run_compare "$root" "$base_hgl" "$new_hgl" "$scratch/out-rejected"
[ "$got_status" -eq 0 ] || fails "equal failures exit $got_status: $got_out"
ok "equal non-zero exits on both sides pass"

# 5. A group with no program fails.
root=$scratch/empty
tree "$root"
rm -rf -- "$root/crates"
run_compare "$root" "$base_hgl" "$new_hgl" "$scratch/out-empty"
[ "$got_status" -eq 1 ] || fails "an empty group exits $got_status, not 1: $got_out"
case $got_out in *"group 'crates fixtures' matched 0 programs"*) ;; *) fails "the empty group is not named: $got_out" ;; esac
ok "an empty group fails and is named"

# 6. Two example directories whose names differ only by a trailing newline keep
# their own output. "flip" differs between the binaries, and the sibling that
# sorts after it would overwrite the difference if both shared an output name.
root="$scratch/newline-dir"
tree "$root"
mkdir -- "$root/examples/flip"
mkdir -- "$root/examples/flip
"
run_compare "$root" "$base_hgl" "$new_hgl" "$scratch/out-newline"
[ "$got_status" -eq 1 ] || fails "a difference hidden by a trailing newline exits $got_status, not 1: $got_out"
case $got_out in *"examples: 4"*) ;; *) fails "the two example directories are not both counted: $got_out" ;; esac
case $got_out in *"dir_examples_flip"*) ;; *) fails "the differing example is not named: $got_out" ;; esac
ok "a trailing newline does not merge two example outputs"

# 7. Usage and binary errors exit 2.
root=$scratch/usage
tree "$root"
run_compare "$root" "$base_hgl" "$new_hgl"
[ "$got_status" -eq 2 ] || fails "wrong argument count exits $got_status, not 2"
case $got_out in *usage:*) ;; *) fails "no usage line: $got_out" ;; esac
printf 'not a program\n' > "$scratch/not-executable"
run_compare "$root" "$scratch/not-executable" "$new_hgl" "$scratch/out-usage"
[ "$got_status" -eq 2 ] || fails "a non-executable binary exits $got_status, not 2"
case $got_out in *"binary is not executable"*) ;; *) fails "no binary message: $got_out" ;; esac
ok "usage and a non-executable binary exit 2"
