#!/usr/bin/env bash
# Run in the publish job's artifact directory after checking the tag and
# sidecars. The manifest is also a checksum list for sha256sum -c.
set -euo pipefail

if [[ $# != 6 || ! $1 =~ ^[0-9a-f]{40}$ || ! $2 =~ ^[0-9a-f]{40}$ ]]; then
    echo "usage: $0 TAG_COMMIT BUILD_COMMIT MACOS LINUX MACOS_DEBUG LINUX_DEBUG" >&2
    exit 2
fi
printf '# tag-commit=%s\n# build-commit=%s\n' "$1" "$2"
shift 2
sha256sum -- "$@"
