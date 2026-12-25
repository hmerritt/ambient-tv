# Ambient TV on Mac and iPhone

Run the commands below from `app-next`. Use rustup with the repository toolchain. The Mac target requires macOS 12 or later and a Metal-capable Mac. The iPhone target requires iOS 16 or later. Both use the same Rust controller as Android. The Apple targets use AppKit and UIKit through Rust bindings. The C entry point only calls into the Rust static library.

## Try it on a Mac

With Apple's Command Line Tools and Python 3 installed, double-click `apple/demo.command` or run

```sh
./apple/demo.command
```

With a server or RSS feed in `config/local.json`, the launcher builds and opens `build/Debug/Ambient TV.app`. The app reads the feed directly and keeps running after the command exits.

Without a configured feed, or when you specify a scenario such as `./apple/demo.command mixed`, the launcher builds a separate app under `build/Demo` with temporary playback data. This mode needs ffmpeg with libx264 and an open terminal to serve generated media on 127.0.0.1 port 8765. Quit the app to stop the server. Try `clips` for video handoffs or `broken` for recovery from a missing clip.

Click or press Space, Return or Right Arrow to show the skip arrow. Repeat within eight seconds to skip. Drag the window edges to resize. Use the green window button or Control-Command-F to toggle native full screen. The window remembers its frame. The Mac target is a standalone app.

## Use a feed

Copy `config/example.json` to `config/local.json` if you do not already have a local configuration. Provide an HTTPS server base URL or a full HTTPS RSS feed URL. See [configuration](../README.md#configuration) for the keys. Rebuild when the file changes. Debug builds with no local file use the empty example and display a white background while waiting for media.

```sh
./apple/mac.sh
open "build/Debug/Ambient TV.app"
```

The scripts package one JSON file plus the shared font, license and icons. Any keys in the bundle are readable. Keep analytics off unless deliberately configured. With weather keys the app requests location for local weather. Denying access leaves the clock available. The app stores its cache and playback history separately under Library/Caches and Library/Application Support.

## Xcode and iPhone

Install full Xcode with the iOS SDK and an iPhone Simulator runtime. Select the full installation in Xcode's command line tools settings. On Apple silicon run

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
open apple/AmbientTV.xcodeproj
```

Use `x86_64-apple-ios` for an Intel simulator. A universal Mac build needs both `aarch64-apple-darwin` and `x86_64-apple-darwin`. Select **Ambient TV iPhone** or **Ambient TV Mac** and the matching destination. Select your development team under Signing & Capabilities for a physical iPhone. The build phase compiles the Rust library for each selected architecture. No separate project generator is required.

To build and launch the iPhone app on the simulator, run

```sh
./apple/demo.command --iphone
```

With a server or RSS feed in `config/local.json`, the launcher installs the regular Debug app using the same configuration as Android. The app connects directly to the feed and continues running after the command exits. The launcher prefers a running iPhone. Otherwise it boots one on the newest available iOS runtime. It opens the device in Device Hub on Xcode 27 or Simulator on earlier versions.

Without a configured feed, or with an explicit scenario like `./apple/demo.command --iphone mixed`, the launcher installs a separate demo bundle with generated test patterns. Only this mode requires ffmpeg and an open terminal to serve the media. The Mac and iPhone demos use the same port, so run one at a time.

When launching directly from Xcode, run `python3 tools/fixtures.py` with ffmpeg on PATH, then set the target's Debug build setting `AMBIENT_CONFIG` to `fixture`. Port 8765 must be available. Loopback on a physical phone points to the phone itself, so use an HTTPS feed there. A simulator compile check can also be run from the terminal.

```sh
xcodebuild -project apple/AmbientTV.xcodeproj -scheme 'Ambient TV iPhone' \
  -configuration Debug -destination 'generic/platform=iOS Simulator' \
  AMBIENT_CONFIG=fixture CODE_SIGNING_ALLOWED=NO build
```

Tap once to reveal the arrow and again to skip. Rotate between portrait and either landscape orientation. Media fills the display and the labels use the safe area. Leaving the foreground releases the player. Returning restores the current item.

## Release

Use `CONFIGURATION=Release ./apple/mac.sh` for a local optimized Mac build or archive the selected Xcode scheme with a signing team. Release packaging runs the shared feed validator and rejects demo profiles. The command line script uses ad hoc signing only. Distribution signing, provisioning and notarization are separate steps.
