#!/bin/sh
# Run from app-next. Only package the selected config, never the config tree.
set -eu
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
dest=$1
profile=${AMBIENT_CONFIG:-local}
case "$profile" in
  ''|*[!a-zA-Z0-9_-]*) echo "Invalid AMBIENT_CONFIG" >&2; exit 1;;
esac
file="config/$profile.json"
if [ "${CONFIGURATION:-Debug}" = Release ]; then
    case "$profile" in example|benchmark|fixture|regression) echo "A production feed is required" >&2; exit 1;; esac
    (unset SDKROOT IPHONEOS_DEPLOYMENT_TARGET; cargo run --locked -q -p data --bin validate-config -- "$file")
elif [ "$profile" = local ] && [ ! -f "$file" ]; then
    echo 'No config/local.json. Using config/example.json (no feed).' >&2
    file=config/example.json
fi
mkdir -p "$dest/icons"
assets=android/app/src/main/assets
cp "$assets"/*.ttf "$assets/LICENSE" "$dest/"
cp "$assets"/icons/*.png "$dest/icons/"
cp "$file" "$dest/config.json"
if [ "${PLATFORM_NAME:-macosx}" = macosx ]; then
    cp apple/Ambient.icns "$dest/"
fi
