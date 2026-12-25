#!/bin/sh
# Build exactly the architecture slices requested by Xcode, including simulator builds.
set -eu
cd "$SRCROOT/.."
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
export CARGO_TARGET_DIR="$PWD/target"
profile=debug
if [ "$CONFIGURATION" = Release ]; then profile=release; fi
set --
for arch in $ARCHS; do
    case "$PLATFORM_NAME-$arch" in
        macosx-arm64) target=aarch64-apple-darwin;;
        macosx-x86_64) target=x86_64-apple-darwin;;
        iphoneos-arm64) target=aarch64-apple-ios;;
        iphonesimulator-arm64) target=aarch64-apple-ios-sim;;
        iphonesimulator-x86_64) target=x86_64-apple-ios;;
        *) echo "error: Unsupported architecture $PLATFORM_NAME-$arch" >&2; exit 1;;
    esac
    if [ "$profile" = release ]; then
        cargo build --locked --release --target "$target" -p ambient-apple
    else
        cargo build --locked --target "$target" -p ambient-apple
    fi
    set -- "$@" "$CARGO_TARGET_DIR/$target/$profile/libambient_apple.a"
done
mkdir -p "$DERIVED_FILE_DIR"
xcrun lipo -create "$@" -output "$DERIVED_FILE_DIR/libambient_apple.a"
