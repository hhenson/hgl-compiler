#!/usr/bin/env bash
# Checks scripts/compare-emit.sh with stand-in `hgl` binaries, not the compiler,
# under /bin/bash: on macOS that is bash 3.2, which must stay supported. Covers a
# matching pair, a differing output, a differing exit status, equal failures, an
# empty group, usage errors, names with spaces and newlines in a path that has
# spaces, and programs emitted side by side. Run from the repository's root, with no submodules needed:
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
# for "rejected" in both. With "unended" its last line has no end. Rules match the last path component only, never a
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
case $name in *unended*) printf 'no line end' ;; esac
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

# 8. HGL_EMIT_JOBS programs run at a time: that many are alive at once, and never
# more. Each stand-in has a file in $LIVE while it runs. It adds the file and
# counts under one lock, so the last of too many always sees them all, however
# short their overlap. It stays until $LIMIT were seen together once, for at most
# ten seconds.
cat > "$scratch/live-hgl" <<'STAND_IN'
#!/bin/sh
# The lock is a file that `set -C` refuses to make twice. Not `mkdir`: that of
# uutils 0.10 can succeed for two programs at once.
lock() {
  waits=0
  until (set -C; : > "$SEEN/lock") 2>/dev/null; do
    waits=$((waits + 1))
    if [ "$waits" -ge 1000 ]; then : > "$SEEN/stuck"; exit 1; fi
    sleep 0.01
  done
}
unlock() { rm "$SEEN/lock"; }
lock
: > "$LIVE/$$"
count=$(ls "$LIVE" | wc -l)
[ "$count" -le "$LIMIT" ] || : > "$SEEN/more"
[ "$count" -lt "$LIMIT" ] || : > "$SEEN/limit"
unlock
tries=0
while :; do
  sleep 0.05
  tries=$((tries + 1))
  if [ -e "$SEEN/limit" ] || [ "$tries" -ge 200 ]; then break; fi
done
lock
rm "$LIVE/$$"
unlock
STAND_IN
chmod +x "$scratch/live-hgl"
tree "jobs"
for jobs in 1 2 3; do
  export LIMIT=$jobs LIVE=$scratch/live-$jobs SEEN=$scratch/seen-$jobs
  mkdir "$LIVE" "$SEEN"
  HGL_EMIT_JOBS=$jobs run_compare "$root" "$scratch/live-hgl" "$scratch/live-hgl" "$scratch/out-live-$jobs"
  [ "$got_status" -eq 0 ] || fails "HGL_EMIT_JOBS=$jobs exits $got_status: $got_out"
  [ ! -e "$SEEN/stuck" ] || fails "HGL_EMIT_JOBS=$jobs: a stand-in never got the lock"
  [ -e "$SEEN/limit" ] || fails "HGL_EMIT_JOBS=$jobs never ran $jobs at a time"
  [ ! -e "$SEEN/more" ] || fails "HGL_EMIT_JOBS=$jobs ran more than $jobs at a time"
done
for jobs in 0 many -1; do
  HGL_EMIT_JOBS=$jobs run_compare "$root" "$base_hgl" "$new_hgl" "$scratch/out-jobs"
  [ "$got_status" -eq 2 ] || fails "HGL_EMIT_JOBS=$jobs exits $got_status, not 2"
  expect_output "HGL_EMIT_JOBS" "HGL_EMIT_JOBS=$jobs is not named"
done
ok "HGL_EMIT_JOBS sets how many programs run at a time"

# 9. Side by side, each of many programs has its own log with one exit line, and
# a difference in one of them is the only one reported.
tree "many"
for n in $(seq 1 200); do printf 'x\n' > "$root/crates/one/fixtures/many $n.hgl"; done
printf 'x\n' > "$root/crates/one/fixtures/many changed.hgl"
HGL_EMIT_JOBS=16 compare_pair many
[ "$got_status" -eq 1 ] || fails "one difference among many exits $got_status, not 1: $got_out"
expect_output "programs compared: 209 " "not every program is counted"
[ "$(grep -c '^diff ' <<< "$got_out")" -eq 1 ] || fails "not one difference: $got_out"
expect_output "many changed" "the one that differs is not named"
logs=0
for log in "$scratch/out-many/base/logs"/*.log; do
  [ "$(grep -c '^exit ' "$log")" -eq 1 ] || fails "not one exit line in $log"
  [ "$(grep -c '^wrote ' "$log")" -eq 1 ] || fails "not one program's output in $log"
  logs=$((logs + 1))
done
[ "$logs" -eq 209 ] || fails "$logs logs for 209 programs"
ok "programs side by side keep a log each, and one difference among many is reported"

# 10. Two programs whose names give the same output directory are an error.
tree "same-name"
mkdir -p "$root/crates/one/fixtures/a"
printf 'x\n' > "$root/crates/one/fixtures/a/b.hgl"
printf 'x\n' > "$root/crates/one/fixtures/a_b.hgl"
compare_pair same-name
[ "$got_status" -eq 1 ] || fails "a shared output directory exits $got_status, not 1: $got_out"
expect_output "not every program was emitted and logged" "the shared output directory is not reported"
ok "two programs never share a log"

# 11. An example named like another example's log keeps its own output.
tree "log-name"
mkdir "$root/examples/demo" "$root/examples/demo.log"
compare_pair log-name
[ "$got_status" -eq 0 ] || fails "an example named like a log exits $got_status: $got_out"
expect_output "programs compared: 10 (core tests: 4, crate fixtures: 1, examples: 4, core: 1); files compared: 20;" \
  "an example named like a log lost a file"
ok "an example named like another's log keeps its output"

# 12. The exit status has a line of its own after output with no line end.
tree "unended"
printf 'x\n' > "$root/crates/one/fixtures/unended.hgl"
compare_pair unended
[ "$got_status" -eq 0 ] || fails "output with no line end exits $got_status: $got_out"
log=$scratch/out-unended/base/logs/crates_one_fixtures_unended.hgl.log
[ "$(grep -c '^exit 0$' "$log")" -eq 1 ] || fails "no exit line of its own: $(cat "$log")"
ok "the exit status has its own line after output with no line end"
