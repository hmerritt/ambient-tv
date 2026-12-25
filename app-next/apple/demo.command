#!/bin/sh
# Double-click in Finder for the Mac demo, or use --iphone for Simulator.
set -eu
cd "$(dirname "$0")/.."
export PATH="$PWD/.work/venv/bin:$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
export AMBIENT_DEMO=1 CONFIGURATION=Debug AMBIENT_CONFIG=fixture AMBIENT_BUILD_DIR=build/Demo
if [ "${1:-}" = --iphone ]; then
    if [ -z "${DEVELOPER_DIR:-}" ] && [ -d /Applications/Xcode.app/Contents/Developer ]; then
        export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer
    fi
    if ! xcrun --sdk iphonesimulator --show-sdk-path >/dev/null; then
        echo "Install Xcode, then open it and install the iOS platform and Simulator runtime." >&2
        exit 1
    fi
else
    apple/mac.sh
fi
export AMBIENT_FIXTURE_PORT=8765
exec python3 tools/apple_demo.py "$@"
