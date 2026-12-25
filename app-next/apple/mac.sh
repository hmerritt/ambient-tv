#!/bin/sh
# Command line build for Macs with only the Command Line Tools installed.
set -eu
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
export CONFIGURATION=${CONFIGURATION:-Debug}
export MACOSX_DEPLOYMENT_TARGET=12.0
profile=debug
if [ "$CONFIGURATION" = Release ]; then profile=release; fi
dest="${AMBIENT_BUILD_DIR:-build/$CONFIGURATION}/Ambient TV.app"
mkdir -p "$dest/Contents/MacOS"
sh apple/resources.sh "$dest/Contents/Resources"
if [ "$profile" = release ]; then
    cargo build --locked -p ambient-apple --release
    id=com.hmerritt.ambient.tv
else
    cargo build --locked -p ambient-apple
    id=com.hmerritt.ambient.tv.next
    if [ "${AMBIENT_DEMO:-0}" = 1 ]; then id="$id.demo"; fi
fi
sed -e "s/\$(PRODUCT_BUNDLE_IDENTIFIER)/$id/g" -e 's/$(EXECUTABLE_NAME)/Ambient TV/g' apple/Mac.plist > "$dest/Contents/Info.plist"
if [ "$id" = com.hmerritt.ambient.tv.next.demo ]; then
    # Opening the production URL scheme should never start a local test feed.
    plutil -remove CFBundleURLTypes "$dest/Contents/Info.plist"
fi
xcrun clang -mmacosx-version-min=12.0 -Wl,-dead_strip -o "$dest/Contents/MacOS/Ambient TV" apple/main.c \
  "${CARGO_TARGET_DIR:-target}/$profile/libambient_apple.a" -lobjc -lc++ -liconv \
  -framework AppKit -framework CoreGraphics -framework CoreFoundation -framework Foundation \
  -framework AVFoundation -framework CoreVideo -framework CoreMedia -framework CoreText \
  -framework Metal -framework QuartzCore -framework ImageIO -framework Security \
  -framework CoreLocation -framework Network -framework SystemConfiguration
codesign --force --sign - "$dest"
echo "$PWD/$dest"
