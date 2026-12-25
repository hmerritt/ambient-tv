# Ambient TV Next

Ambient TV Next is a standalone Rust app for Android, macOS and iPhone. All three use the same playback controller, feed, caches and scene layout.

## Mac and iPhone

Run `./apple/demo.command` on Mac or `./apple/demo.command --iphone` for the iPhone simulator. Both use the feed in `config/local.json` by default. Without a configured feed, or when you add `mixed`, they play generated photos and video. The [Apple setup guide](apple/README.md) covers dependencies, the simulator, device signing and production feeds.

## Android

Android targets API 24 and later on TV, phone and tablet. The launcher extends NativeActivity. The system screensaver owns a separate noninteractive SurfaceView. Both load libambient_tv.so. There is no React Native, Expo, Metro, Hermes or ExoPlayer dependency.

[Framework and starter guide](framework/README.md) · [Verification and measurements](TESTING.md) · [Vulkan vs OpenGL ES on POCO X7 Pro](VULKAN.md)

### Run locally on Android

Use JDK 17, the Android SDK with platform and build tools 37, NDK 29.0.14206865, rustup and cargo-ndk. Set ANDROID_HOME and make adb available. The Gradle wrapper uses Gradle 9.6.0 and AGP 9.5.0. The toolchain files request Rust 1.94.0 for arm64-v8a, armeabi-v7a, x86 and x86_64. Run from this directory in PowerShell.

```powershell
cargo install cargo-ndk --version 4.1.2 --locked
python tools/import_config.py
android\gradlew.bat -p android :app:assembleDebug
adb devices
adb -s $serial install -r android/app/build/outputs/apk/debug/app-debug.apk
adb -s $serial shell am start -W -n com.hmerritt.ambient.tv.next/com.hmerritt.ambient.tv.MainActivity
```

Set `$serial` to the intended adb serial first. For a faster emulator build append `-PrustAbis=x86_64` to the Gradle command. Debug installs as **Ambient TV Next** alongside the existing app. Select it under Android's screen saver settings to use it as a dream. The first tap or remote Select reveals the arrow. The second skips the visible background. Home stops rendering and releases active decoders.

### Configuration

The import step is optional and runs once. It reads literal settings from the existing local env.js without executing JavaScript, leaves analytics off and refuses to overwrite config/local.json. Alternatively copy config/example.json to config/local.json and fill in either `server` (base URL, automatically appends `/assets`) or `rss` (complete RSS or Atom feed URL). The server takes precedence. With no feed the app keeps the white background and retries. Use HTTPS for feeds and media. HTTP is reserved for loopback fixtures.

| Key | Purpose |
| --- | --- |
| title, interval | Loading title and display interval in seconds. The default interval is 120. |
| weather | Primary and alternate OpenWeather keys. Leave empty for a clock alone. The app uses a last-known position. Only the launcher requests access. |
| analytics | Off by default. To opt in provide an object with endpoint and domain for Plausible. |
| decoders | Set to 1 to force one decoder, otherwise allow overlapping playback and fall back on allocation failure. |

Local configuration is ignored by Git. The Android and Apple builds embed the selected configuration. Never treat bundled API keys as confidential. Use restricted client credentials or a server proxy before distribution. The optional `-PambientConfig=fixture` and `-PambientConfig=benchmark` profiles use only synthetic local media.

## Design

- [framework/](framework/) owns the NativeActivity callback table, thread and surface lifecycle, events, redraws and timers, OpenGL ES 2 (default), optional direct Vulkan 1.1 rendering, text/image upload and the optional NDK MediaCodec player. Video uses a Java MediaExtractor with a Rust-backed MediaDataSource. OpenGL ES uses SurfaceTexture callbacks. Vulkan imports private decoder images via AHardwareBuffer. Decoded pictures never pass through a CPU RGBA conversion.
- [crates/application/](crates/application/) owns each session. It cancels pending work on suspension, checks completion IDs and admits a new layer only after photo upload or the first video frame. The [Android adapter](crates/android/) supplies the launcher and dream services.
- The [Apple adapter](crates/apple/) connects the controller to [the Apple runtime](framework/src/apple/). AppKit and UIKit handle input, window geometry and application state. Metal renders photos, AVFoundation video frames and Core Text labels. The AVFoundation resource loader reads the shared compressed video cache.
- [crates/scene/](crates/scene/) owns the timeline, credit formatting, density-scaled layout and easing. The first photo or video appears at full opacity, including after a retry or resume. Transitions between assets still take three seconds. The clock and credits keep their own timing. A static photo sleeps until the next deadline, new input or explicit redraw. A playing video wakes the renderer when SurfaceTexture signals a frame.
- The launcher and screensaver share a one-time loading title. Only a fresh installation without cached media shows it. The marker lives with playback history outside the cache, so clearing cached assets or switching feeds never restores the title. Selection and photo decoding start while Android sets up graphics. Returning sessions defer empty buffers until the asset is ready, with a one-second fallback to the white canvas for slow loads.
- [crates/data/](crates/data/) owns parsing, selection, persistence, weather, analytics and streaming. The metadata caches last 24 hours for the server and two hours for RSS. Failed refreshes retain the last valid feed. Weather readings last four hours and retry after five minutes. Photo and compressed video stores each have a 128 MiB disk budget. A background task requests up to 1 MiB at a time and queues up to eight 256 KiB pages of compressed video per player. Playback can start with the first page. Seeking replaces the queue, except when probing the last page for the MP4 index.
- [android/](android/) owns Android identity, launcher, screensaver, permissions, assets and build variants. Original art and the Roboto Medium font are copied locally. Roboto is copyright 2011 Google Inc., licensed under Apache 2.0. See android/app/src/main/assets/LICENSE.

The playlist prefers an unseen photograph after a video. In single-decoder mode, an already seen photo can bridge clips without clearing the set of played videos. When there are no photos, the renderer saves the current image before starting the replacement decoder. If the replacement fails, it restarts the previous video. A one-item video loops in place. Failed media URLs are skipped for five minutes while other items are available. If everything fails on cold start, the app retries after five seconds, then at the configured interval.

The launcher accepts `ambient-tv://open`. Its accessibility description includes the time, available weather, scene credits and skip instructions. On TV, automatic playback respects the system's idle timer. Only a video selected by the user can keep the TV awake. The system manages the screensaver separately.

### Preparing the next background

After a background appears, the app records the view. On an unmetered connection it also prepares one more item while the session is active. Metered connections still support active playback and feed refresh. Photos stream to a temporary file and move into the cache when complete. For MP4s the app saves up to 5 MiB of compressed data, normally the first 4 MiB and the last four 256 KiB pages. The end can contain the playback index. A server that ignores ranges gets one bounded sequential read. Unknown lengths, missing pages or unusual indexes can still require network access at playback time.

The next item uses the existing cache budgets. Prefetch holds only transfer buffers and opens no decoder. Active video reads take priority. Home cancels extra transfers and keeps completed data. Returning to the same session restores the current background.

The launcher and screensaver share a small record per feed. On a new session, the app checks that the prepared item is still eligible and its files are present. It then tries other eligible cached items before loading normally. A local hit can appear while an expired feed refreshes. The refreshed list applies to future selections, so a recently removed item may appear once. A timer change or skip also reuses the prepared item. Only displaying an item counts as a view.

## Release rehearsal

Release builds require a real configuration file with an HTTPS server or feed. The build rejects missing, example and test profiles, malformed JSON and invalid playback settings. The bundle verifier checks the configuration embedded in the AAB again. These checks do not test server availability.

```powershell
android\gradlew.bat -p android :app:bundleRelease
python tools/verify_bundle.py --bundletool .work/bundletool.jar
```

Release uses com.hmerritt.ambient.tv with the existing MainActivity and AmbientDreamService identities. The local baseline is code 40. Code 41 and version 2.0.0 are provisional. Set `-PversionCodeOverride=<code>` after checking the highest Play code. The release AAB is unsigned in android/app/build/outputs/bundle/release/. Supply the correct upload signing key outside source control. Only an update signed with compatible app signing credentials can upgrade installed copies. Use disposable devices for local debug-signed upgrades.

The new app ignores the old React Native database. History lives in new per-feed files under no_backup, with separate disposable caches. There is no data-clearing operation on upgrade. Android retains system settings and compatible permission grants. Keep the original source tree available for a corrective build. No publication is automated.
