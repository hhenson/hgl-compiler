#!/usr/bin/env bash
# Checks copy_staged_tree (scripts/hgraph-dependencies.sh), which the SDK
# provisioning and the release packaging copy a read-only staged tree with,
# on any platform: once with the system's chmod, and once with a stand-in
# that reads its arguments as BSD chmod (macOS) does, where the options end
# at the mode and a later `--` is a file name. Run from the repository's root.
set -euo pipefail

scratch=$(mktemp -d "${TMPDIR:-/tmp}/check-staged-copy.XXXXXX")
trap 'chmod -R -- u+w "$scratch"; rm -rf -- "$scratch"' EXIT
# Absolute, so the stand-ins in PATH and the staged source still resolve
# where a check changes directory, with a relative TMPDIR too (#1859).
scratch=$(cd -- "$scratch" && pwd)
# shellcheck source=hgraph-dependencies.sh
source scripts/hgraph-dependencies.sh

# BSD chmod: options, then the mode, then every other argument is a file.
mkdir -- "$scratch/bsd"
cat > "$scratch/bsd/chmod" <<'STAND_IN'
#!/usr/bin/env bash
options=()
while [[ ${1:-} == -[RHLPfhv] || ${1:-} == -- ]]; do
    [[ $1 == -- ]] && { shift; break; }
    options+=("$1")
    shift
done
mode=$1
shift
for file in "$@"; do
    [[ -e $file ]] || { echo "chmod: $file: No such file or directory" >&2; exit 1; }
done
exec /bin/chmod ${options[@]+"${options[@]}"} "$mode" "$@"
STAND_IN
chmod +x "$scratch/bsd/chmod"
[[ -x /bin/chmod ]] || { echo "check-staged-copy: /bin/chmod is needed" >&2; exit 1; }

ok() { echo "ok: $*"; }
fails() { echo "FAILED: $*" >&2; exit 1; }
mode_of() { stat -c %a -- "$1" 2> /dev/null || stat -f %Lp -- "$1"; }

# A staged tree as a builder leaves it: read-only, with an executable.
staged=$scratch/staged
mkdir -p -- "$staged/include/date"
echo header > "$staged/include/date/date.h"
printf '#!/bin/sh\n' > "$staged/tool.sh"
chmod 555 "$staged/tool.sh"
chmod 444 "$staged/include/date/date.h"
chmod 555 "$staged/include/date" "$staged/include" "$staged"

# The old order, as the stand-in reads it, is the failure on macOS. Its setup
# must succeed first, or a failing setup would pass for the failing chmod.
mkdir -- "$scratch/old" || fails "the old-order setup: mkdir failed"
cp -a -- "$staged/." "$scratch/old/" || fails "the old-order setup: cp failed"
if old_error=$(PATH=$scratch/bsd:$PATH; chmod -R u+w -- "$scratch/old" 2>&1); then
    fails "the stand-in accepts a -- after the mode: it does not read as BSD chmod"
fi
[[ $old_error == "chmod: --: No such file or directory" ]] || fails "the old order failed otherwise: $old_error"
ok "the stand-in rejects a -- after the mode, as BSD chmod does"

# A failing copy is the helper's failure, with cp's own status, in an `||` list
# too, where bash switches `set -e` off inside the function: once with nothing
# copied, and once with every file copied and the status still an error (cp's
# 23), which a chmod that then succeeds must not hide. The stand-in exits 99
# where the real cp it runs fails, so that fault is not taken for the status
# under test.
mkdir -- "$scratch/cp"
for failure in nothing everything; do
    cat > "$scratch/cp/cp" <<STAND_IN
#!/usr/bin/env bash
if [[ $failure == everything ]]; then
    /bin/cp "\$@" || exit 99
fi
exit 23
STAND_IN
    chmod +x "$scratch/cp/cp"
    mkdir -p -- "$scratch/$failure-copy/build"
    status=0
    (PATH=$scratch/cp:$PATH; copy_staged_tree "$staged" "$scratch/$failure-copy/build/date-src") 2> /dev/null ||
        status=$?
    [[ $status == 23 ]] || fails "a copy that fails with $failure copied: the helper's status is $status, not 23"
    [[ $failure == nothing || -e $scratch/$failure-copy/build/date-src/tool.sh ]] ||
        fails "the copy that fails with everything copied copied nothing"
    ok "a copy that fails with $failure copied is the helper's failure, status 23"
done

for flavour in system bsd; do
    destination=$scratch/$flavour-copy/build/_deps/date-src
    mkdir -p -- "$(dirname -- "$destination")"
    if [[ $flavour == bsd ]]; then
        (PATH=$scratch/bsd:$PATH; copy_staged_tree "$staged" "$destination") || fails "$flavour chmod: the copy failed"
    else
        copy_staged_tree "$staged" "$destination" || fails "$flavour chmod: the copy failed"
    fi
    # The owner can write everywhere in the copy, and the other bits are kept.
    [[ -w $destination && -w $destination/include/date && -w $destination/include/date/date.h ]] ||
        fails "$flavour chmod: the copy is not writable"
    [[ $(mode_of "$destination/tool.sh") == 755 ]] || fails "$flavour chmod: tool.sh is not 755"
    [[ $(mode_of "$destination/include/date/date.h") == 644 ]] || fails "$flavour chmod: date.h is not 644"
    [[ $(mode_of "$destination/include") == 755 ]] || fails "$flavour chmod: a directory is not 755"
    [[ $(< "$destination/include/date/date.h") == header ]] || fails "$flavour chmod: date.h changed"
    # The staged tree is as it was.
    [[ ! -w $staged/include/date/date.h && $(mode_of "$staged/tool.sh") == 555 ]] ||
        fails "$flavour chmod: the staged tree was changed"
    ok "$flavour chmod: the staged copy is writable, with its other modes kept, and the original untouched"
done

# A path with a space or a leading dash is one argument.
odd=$scratch/odd
mkdir -p -- "$odd/-a b"
(PATH=$scratch/bsd:$PATH; cd -- "$odd" && copy_staged_tree "$staged" "-a b/copy") || fails "an odd path failed"
[[ -w $odd/-a\ b/copy/tool.sh ]] || fails "an odd path was not made writable"
ok "a path with a space and a leading dash is kept"
