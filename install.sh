#!/usr/bin/env bash
# Launch only a local binary. In particular, --check must not build or fetch.
set -euo pipefail
CHALDEA_PACKAGE_ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
suffix=
case "$OSTYPE" in
    msys*|cygwin*) suffix=.exe ;;
esac
binary="$CHALDEA_PACKAGE_ROOT/bin/chaldea-install$suffix"
if [[ ! -e "$binary" ]]; then
    binary="$CHALDEA_PACKAGE_ROOT/target/release/chaldea-install$suffix"
fi
if [[ ! -f "$binary" || ! -x "$binary" || -L "$binary" ]]; then
    echo 'Missing trusted installer. Use the platform archive or run cargo build --release --locked -p chaldea-install in the source root.' >&2
    exit 2
fi
if [[ -n "$suffix" ]]; then
    CHALDEA_PACKAGE_ROOT=$(cygpath -aw "$CHALDEA_PACKAGE_ROOT")
fi
export CHALDEA_PACKAGE_ROOT
exec "$binary" "$@"
