#!/usr/bin/env bash
# Compares the C++ that `hgl` writes before and after a change (#5510): builds
# `hgl` of the merge base and of the checkout, and gives both to compare-emit.sh.
# The step `pr-compare-emit` of recipe.toml runs it from the repository's root.
#
# The result is information: a change may be meant to alter the C++. So it exits
# 0 whatever it finds, and says "not compared" with the reason where it cannot
# compare. It stops itself after HGL_COMPARE_SECONDS, before the step's limit
# would fail the build.
#
# Both compilers read the checkout's specification, core and programs, so a
# difference is the compiler's own. The builder gives HGL_AI_BASE_SHA and
# HGL_AI_BUILD_DIR.
set -uo pipefail

limit=${HGL_COMPARE_SECONDS:-1200}
# The first lines that are shown of each program's difference.
shown=12
# The line of `hgl emit` that names the output directory, as in compare-emit.sh.
wrote='^wrote [0-9][0-9]* files* for [^ ]* to '

say() { echo "pr-compare-emit: $*"; }
skip() {
  say "not compared: $*"
  exit 0
}

# Builds `hgl` in the directory $1 with the further arguments, and prints its path.
build() {
  local tree=$1
  shift
  (cd "$tree" && cargo build --locked -p hgl_cli --bin hgl --message-format=json-render-diagnostics "$@") \
    | sed -n 's/.*"executable":"\([^"]*\)".*/\1/p' | tail -n 1
}

# Prints the first lines of each program's difference, then all the names.
report() {
  local out=$1 log name text lines count=0 total=0 names=""
  for log in "$out"/base/logs/*.log; do
    name=${log##*/}
    name=${name%.log}
    total=$((total + 1))
    text=$(
      diff -I "$wrote" "$log" "$out/new/logs/$name.log"
      # A program that one of the two refuses may have no directory there.
      if [ -d "$out/base/files/$name" ] && [ -d "$out/new/files/$name" ]; then
        diff -r -I "$wrote" "$out/base/files/$name" "$out/new/files/$name"
      elif [ -d "$out/base/files/$name" ]; then
        echo "only the base has an output directory"
      elif [ -d "$out/new/files/$name" ]; then
        echo "only the change has an output directory"
      fi
    )
    [ -n "$text" ] || continue
    count=$((count + 1))
    names+="  $name"$'\n'
    lines=$(grep -c '' <<< "$text")
    echo "--- $name"
    head -n "$shown" <<< "${text//"$out/"/}"
    if [ "$lines" -gt "$shown" ]; then echo "... $((lines - shown)) more lines"; fi
  done
  say "the C++ or the output of $count of $total programs differs ('/' in a name is written '_'):"
  printf '%s' "$names"
}

compare() {
  local ref=${HGL_AI_BASE_SHA:-none} work=$HGL_AI_BUILD_DIR/compare-emit
  local base base_hgl new_hgl status summary built
  [ "$ref" != none ] || skip "the build has no base"
  base=$(git merge-base HEAD "$ref") || skip "no merge base with $ref"

  # `-m` gives the files the time of now. With that of their commit, Cargo would
  # take what it built here for an earlier base as up to date. The target
  # directory is not the checkout's, where the two would replace each other.
  rm -rf "$work/tree" "$work/out"
  mkdir -p "$work/tree"
  git archive "$base" | tar -xmf - -C "$work/tree" || skip "the base $base was not unpacked"
  rm -rf "$work/tree/spec"
  cp -R spec "$work/tree/spec" || skip "the specification was not copied"
  git diff --quiet "$base" HEAD -- spec \
    || say "the change moves a pin: both compilers read the new specification and core"

  new_hgl=$(build .) && [ -n "$new_hgl" ] || skip "hgl of the change was not built"
  base_hgl=$(build "$work/tree" --target-dir "$work/target") && [ -n "$base_hgl" ] \
    || skip "hgl of the base $base was not built"
  built=$SECONDS

  export HGL_EMIT_JOBS=${HGL_EMIT_JOBS:-${CARGO_BUILD_JOBS:-}}
  bash scripts/compare-emit.sh "$base_hgl" "$new_hgl" "$work/out" > "$work/compare.log" 2>&1
  status=$?
  summary=$(tail -n 1 "$work/compare.log")
  case $status:$summary in
    0:*) say "no difference" ;;
    # It also exits 1 where it could not compare, without this last line.
    1:*'diff exit 1') report "$work/out" ;;
    *)
      tail -n 20 "$work/compare.log"
      skip "scripts/compare-emit.sh ended with $status"
      ;;
  esac
  say "$summary"
  say "base $base; both compilers built in $built s, compared in $((SECONDS - built)) s"
}

# With `-m` each of the two has a process group, so all that it started ends with it.
set -m
compare &
worker=$!
(
  sleep "$limit"
  kill -TERM -- "-$worker"
) 2> /dev/null &
watch=$!
set +m
wait "$worker" 2> /dev/null
status=$?
kill -TERM -- "-$watch" 2> /dev/null
if [ "$status" -ne 0 ]; then
  say "not compared: stopped with status $status after $SECONDS s (the limit is $limit s)"
fi
exit 0
