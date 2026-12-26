#!/bin/sh
# Run one SDK step. Exec makes INT and TERM reach the supervisor directly.
set -eu
python=$(command -v python3)
# The macOS launcher replaces TMPDIR and SDKROOT, invalidating Cargo caches.
if [ "$python" = /usr/bin/python3 ] && [ "$(uname -s)" = Darwin ]; then
    python=$(xcrun --find python3)
fi
exec "$python" scripts/sdk_pool.py "$@"
