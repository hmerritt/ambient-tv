# Cross-platform verification

Run `cargo test --workspace --locked` from `app-next` and `cargo test --locked -p runtime-core` from `app-next/framework`. The controller tests exercise stale results after a skip, suspension, holding a frame with one decoder, and waiting for the replacement video before starting a transition. The scene tests cover portrait safe areas, landscape resizing, and the original TV layout.

## Apple playback checks

See the [build instructions](apple/README.md). Use synthetic feeds for reproducible checks.

| Check | Expected behavior |
| --- | --- |
| Mixed feed | A still or video appears, credits fade in, and playback moves between photos and clips. |
| Clips with one decoder | The old frame remains visible while the replacement starts. A single clip loops. |
| Broken feed | A missing MP4 leaves the last good picture visible and allows a valid photo to play. |
| Controls and VoiceOver | The scene describes the time and credits. One activation shows the arrow, the next skips. |
| Mac window | Resizing and full screen preserve playback. Minimizing suspends it. Relaunch restores the frame. |
| iPhone | Portrait and both landscape orientations keep text clear of cutouts. Lock and unlock resume the same item. |
| Location and network | With weather configured, exercise permission grant and denial. Check that metered paths defer speculative media. |

The local Mac check used the command line build with loopback media. On 25 December 2026, Xcode 27.3 built and installed the Debug demo on an iPhone 18 Pro simulator running iOS 27.3 (24C64). The mixed feed alternated between photos and video. The first tap revealed the arrow, the second skipped to a new clip, and playback continued through a rotation to landscape and back to portrait. The clock and credits remained visible in both layouts. Reproduce this check with `./apple/demo.command --iphone mixed`. The regular Debug app also played photos and the Forest Dreams MP4 from the live Android feed without a local media server. Physical iPhone testing is still outstanding.

# Android verification report

Local run on 23 December 2026. The baseline was Ambient TV 1.10.18, code 40. The native candidate was built as 2.0.0, code 41. Only local development and test signatures were used. The production bundle has not been published.

## TV playback regressions

Run from `app-next` with a disposable English-language TV emulator on API 24 (x86) or API 36 (x86_64). Install Pillow and put ffmpeg and adb on PATH. Set `$serial` to the emulator serial. The runner resets the benchmark package, serves synthetic media over adb reverse on device port 8766 and denies the test permission prompt.

```powershell
android\gradlew.bat -p android :app:assembleDebug :app:assembleDebugAndroidTest :app:assembleBenchmark -PambientConfig=regression '-PrustAbis=x86,x86_64'
adb -s $serial install -r android/app/build/outputs/apk/debug/app-debug.apk
adb -s $serial install -r android/app/build/outputs/apk/androidTest/debug/app-debug-androidTest.apk
adb -s $serial install -r android/app/build/outputs/apk/benchmark/app-benchmark.apk
adb -s $serial shell am instrument -w com.hmerritt.ambient.tv.next.test/androidx.test.runner.AndroidJUnitRunner
python -B tools/tv_regression.py $serial
```

The Android tests cover the launcher link, TV icons, network policy, screensaver registration and native bridge. The playback runner holds the permission dialog past the startup timeout, checks a mixed playlist with a missing video, verifies accessible controls and compares screen captures after failures in both decoder modes. It also checks decoder release on Home, the white offline fallback, idle behavior and recovery from HTTP 503.

On 24 December 2026 all five instrumentation tests and the playback runner passed on both Android TV API 24 and Google TV API 36. On each emulator, test-signed splits from the unsigned four-ABI bundle opened via `ambient-tv://open`, showed a live-feed photo, advanced on remote input and started the system screensaver.

Separate disposable debug builds on both TVs simulated graphics initialization and presentation failures, a second decoder allocation failure, a metered connection and an expired weather reading with a failed refresh. Both TVs recovered the picture, played the replacement clip with one decoder, deferred speculative media requests and removed the expired reading. Atom and multi-link RSS fixtures also showed the expected credits. These simulations used temporary source changes outside this checkout and are separate from the automated runner above.

## First frame at full opacity on the POCO X7 Pro

On 24 December 2026, the POCO X7 Pro displayed the prepared asset at full opacity on the first app frame in **all 24 cold starts**. Both builds had disk prefetch. The comparison used e50c3db with its 500 ms opening fade and the new startup path. [Individual display timings and frame counts](benchmarks/poco-x7-pro/instant-start.json) include the empty-cache launches separately as pair 0.

| Median time from launch | Photo before | Photo now | Video before | Video now |
| --- | ---: | ---: | ---: | ---: |
| Asset selected | 259 ms | 141 ms | 263 ms | 140 ms |
| Media ready | 330 ms | 243 ms | 390 ms | 342 ms |
| Displayed at 10% opacity | 464 ms | 272 ms | 529 ms | 370 ms |
| Fully displayed | 866 ms | 272 ms | 932 ms | 370 ms |

The new build saved **594 ms (69%) for photos** and **561 ms (60%) for videos** at full opacity. Selection now runs while Android prepares graphics. On the new build the first frames reaching 1%, 10%, 50% and 100% opacity had the same display timestamp. The renderer submitted zero empty or title frames on those launches. Android WindowManager logged a splash surface on 24 of 24 baseline launches and zero of 24 new launches. Other launchers and system animations can behave differently.

The test used 16 distinct photos and 8 distinct videos from the 226-item live feed over Wi-Fi, with no artificial delay. Both optimized arm64 builds ran OpenGL ES on Android 17 with weather and analytics disabled. The runner alternated order, force-stopped each test process and retained its storage. It verified a completed prefetch and matching URL fingerprints in each pair. Timing started immediately before the device launch command and used EGL display timestamps for presentation. These medians exclude cache misses and the first installation launch.

The new build drew the title on its initial uncached launch. A separate on-device check skipped to the next prepared asset and resumed that same asset after Home without rendering an empty frame or title. The scene tests check the three-second crossfade between assets, skip timing and immediate display after a retry or resume.

## Disk prefetch and cold launch

### POCO X7 Pro with the live feed

On 24 December 2026, the POCO X7 Pro (Android 17, API 37) opened the same 16 photos and 8 videos in both builds over Wi-Fi. The prefetch build reached 10% opacity sooner in **all 24 pairs**. Median launch time to that point fell by **274 ms for photos** and **329 ms for videos**.

| Median time from launch | Photo before | Photo with prefetch | Video before | Video with prefetch |
| --- | ---: | ---: | ---: | ---: |
| Media ready | 578 ms | 300 ms | 694 ms | 364 ms |
| Displayed at 10% opacity | 708 ms | 434 ms | 831 ms | 502 ms |
| Displayed at 50% opacity | 866 ms | 592 ms | 989 ms | 652 ms |
| Fully displayed | 1,115 ms | 841 ms | 1,238 ms | 905 ms |

The app took about 240–250 ms to select the asset in both builds. The median interval from selection to readiness fell from 330 to 49 ms for photos and from 430 to 130 ms for videos. Both builds kept the 500 ms opening fade.

The phone fetched the 226-item feed directly, without an artificial delay. Two isolated, optimized arm64 builds (5560d78 and e50c3db) used OpenGL ES with weather and analytics off. Test instrumentation made random picks repeatable, checked matching URLs and recorded Android EGL display timestamps during the fade. Each measurement started at a device log marker immediately before `am start -W`. Android reported every launch as cold. The test alternated launch order, stopped each process between trials and retained app storage.

These results measure a completed prefetch. Each launch used a distinct asset per build, and every measured launch on e50c3db used the previous session’s prepared file or video ranges. Median preparation time after the previous asset became ready was 261 ms for photos and 741 ms for videos. The test allowed preparation to finish before stopping the app. The [individual timings](benchmarks/poco-x7-pro/live-prefetch.json) include the two initial launches with empty caches as pair 0, excluded from the medians. Network and CDN conditions can change between runs.

### Android TV emulator with a delayed server

On 24 December 2026, an API 24 x86 Android TV emulator ran five alternating pairs per media type. Both release-optimized benchmark builds used OpenGL ES, a two-item playlist and the same 500 ms fade. Each pair started from empty test storage. After the first item appeared and the candidate finished prefetching, the runner stopped the process and relaunched it with a 600 ms delay on every server response. The two URLs serve identical content under distinct cache keys.

| Median time from launch | Before (5560d78) | With prefetch | Before p95 | With prefetch p95 |
| --- | ---: | ---: | ---: | ---: |
| Photo ready | 782 ms | 207 ms | 820 ms | 226 ms |
| Photo visible, upper bound | 1,141 ms | 578 ms | 1,187 ms | 641 ms |
| Video ready | 1,477 ms | 278 ms | 1,512 ms | 284 ms |
| Video visible, upper bound | 1,797 ms | 625 ms | 1,812 ms | 657 ms |

Readiness runs from a device log marker before launch through photo upload or first video frame. The visible estimate includes screenshot polling, transfer and part of the fade. Five pairs give a weak estimate of p95. These results isolate network delays on an emulator. Physical TV and live feed timings may differ. [Raw samples and request ranges](benchmarks/android-tv-api24/prefetch.json) include request start times in milliseconds from the host launch call and byte offsets with an exclusive end.

The candidate saved 22,521 bytes per photo and 5,202,123 bytes per 9,920,715-byte MP4 with its index at the end. Each prepared photo opened without a download. Each prepared video became ready before the delayed network could respond. Median process PSS went from 16,026 to 15,452 KiB for photos and 15,607 to 16,845 KiB for video. These are single readings per launch during playback, so they include the active player's buffer. With empty caches and no artificial delay, median readiness went from 206 to 213 ms for photos and 287 to 290 ms for video.

Separate checks on the TV emulator covered rotation, rapid skips, Home and resume, an offline photo restart and a system screensaver launch from disk. With a 150 ms delay per response, the player handed off all 250 frames of a 25 fps clip during prefetch. The 9.960 seconds of source time took 9.962 seconds. Decoder count stayed at one until the single-decoder transition and returned to zero on Home. An API 35 tablet emulator prefetched photos with both unmetered Wi-Fi and mobile data as the active network. All media came from the loopback test server.

To reproduce, use a disposable emulator. From a separate checkout of 5560d78, build and install `:app:assembleBenchmark -PrustAbis=x86 -PambientConfig=benchmark`. Build and install the current revision with the same flags plus `-PgpuBenchmark`. Run `python tools/prefetch_bench.py emulator-5592 --pairs 5` from this directory with your test serial. The script starts its own server, uses device port 8765 and clears only the two benchmark packages between trials. The Rust tests cover expired feeds, delayed refresh, interrupted transfers, stale results, eviction, unavailable ranges and the 5 MiB limit.

## Production video playback

On 24 December 2026, the POCO X7 Pro ran the release-optimized OpenGL ES benchmark variant with `frame-stats`. A local one-item feed selected each production MP4. The phone streamed the original URL with a cold cache. Each run lasted about 12 seconds. The table uses the last five seconds of unique SurfaceFlinger presentation timestamps, after the overlay finished animating. It includes every gap in that window. A burst of presentations after a pause can raise the average rate even while motion looks jerky.

| Source | Build | Presentations/s | p95 gap | Longest gap | Gaps over 60 ms |
| --- | --- | ---: | ---: | ---: | ---: |
| 3840 × 2160 HEVC, 25 fps | Before | 26.25 | 149.67 ms | 606.97 ms | 15 |
| 3840 × 2160 HEVC, 25 fps | With read-ahead and pacing | 25.01 | 41.75 ms | 49.79 ms | 0 |
| 2560 × 1440 HEVC, 29.97 fps | With read-ahead and pacing | 29.97 | 41.51 ms | 41.66 ms | 0 |
| 2400 × 1200 H.264, 24 fps | With read-ahead and pacing | 23.97 | 49.82 ms | 50.01 ms | 0 |

The original 4K run also logged 34 MediaCodec render gaps of at least 100 ms. None appeared in the three updated runs. All three released the decoder on Home. These are single runs on one phone. Network conditions varied and the compositor can present the same video image more than once.

An API 24 Android TV emulator also played a ten-second 960 × 540 H.264 clip at 25 fps and 8.3 Mbit/s. The loopback server delayed each range by 150 ms and the range at 4 MiB by 600 ms. From 4.6 to 27 seconds after video readiness, the app averaged 25.09 draws/s across two loop boundaries. The p95 draw interval was 54 ms and the maximum was 61 ms. This measures app draws on the emulator. Physical TV playback still needs verification.

### Playback speed after a stall

The follow-up clock change keeps the original presentation deadlines when frames arrive late. To check playback speed, enable `-PrustFeatures=frame-stats` in the benchmark build and inspect `VideoTiming` in the RustFrame logs after Home or a loop. Divide `source_us` by `elapsed_us` for playback speed. A value near 1 means video time advanced at real speed. Check the frame count separately because the decoder can skip outdated pictures to catch up.

On the POCO, two production samples advanced 11.792 seconds in 11.795 seconds (1080p H.264 at 24 fps) and 9.720 seconds in 9.722 seconds (4K HEVC at 25 fps). A 59.94 fps synthetic sample handed off all 360 frames on the first pass. These checks preceded the final adjustment to start timing after the first surface handoff and allow a full frame interval for late pictures.

On the final API 24 TV emulator run, delaying the 4 MiB range by 3.2 seconds forced the 25 fps stream to stall. The first and last pictures were 9.960 seconds apart in the file and 9.962 seconds apart at the decoder output. The decoder handed off 219 of 250 pictures on this pass and all 250 on the cached loop. The emulator's software decoder handed off 294, 328 and 329 of 360 pictures on three passes of the 59.94 fps clip. Each pass stayed within 14 ms of the corresponding source span. These checks measure handoff to the surface, which can precede display presentation.

## POCO X7 Pro

These historical measurements used the original three-second opening fade and screenshot polling. The current Rust app displays its first background at full opacity. Use the [paired video benchmark](#paired-video-benchmark) below for decoder timing and memory categories.

The physical device reported model 2412DPC0AG, API 37, Mali-G720 MC7, 2712 × 1220 in landscape and 520 dpi. Android reported thermal status 0 before and after. The phone stayed at its existing display settings. The comparison used the same synthetic 960 × 540 H.264 video at 24 fps, captions and clock, served through localhost. Both caches were warmed. Each iteration force-stopped only the test process, launched it from cold, then sampled after the fade. Order alternated across five pairs. See [raw samples](evidence/poco.json).

| Measurement | Original median | Rust median | Original p95 | Rust p95 |
| --- | ---: | ---: | ---: | ---: |
| Android am start TotalTime | 368 ms | 167 ms | 378 ms | 175 ms |
| First captured frame with visible color bars | 2,390 ms | 2,031 ms | 2,422 ms | 2,062 ms |
| Total process PSS | 190.2 MiB | 98.5 MiB | 192.2 MiB | 99.3 MiB |
| SurfaceFlinger presentation interval | 33.25 ms | 25.06 ms | 49.89 ms | 49.80 ms |

The observed reductions were 55% for Android launch time and 48% for PSS. The color threshold includes screenshot transfer and polling, so it is an upper bound on visible media time. It is separate from decoder readiness. Percentiles use nearest rank. Five launches give a weak estimate of the tail. Frame intervals pool 560 original and 573 native samples, mixing the initial animation and video cadence. They do not establish an FPS, power or input latency improvement. No external power measurement, fixed-refresh trace, warm-process series or physical TV comparison was completed.

The reference build came from an isolated copy of the existing source with package suffix .reference, a separate label, the sample environment, server http://127.0.0.1:8765, app-server fetch mode and cleartext allowed for this fixture build. The release build used arm64-v8a and x86_64. No analytics or weather keys were enabled. The native benchmark variant used .benchmark and the benchmark profile, without the Vulkan probe. Neither temporary comparison package remains on the phone.

## Visual and lifecycle checks

- [Original still](evidence/old-photo.png) and [native still](evidence/new-photo.png) were captured on the same API 36 Google TV emulator at 1920 × 1080, density 320. The mean absolute differences in red, green and blue were 0.180, 0.164 and 0.160 levels out of 255. Differences over ten levels were confined to the bottom text region. The original and native dark clock both occupied pixel rows 920 through 985. Small text rasterization differences remain.
- [Original clip](evidence/legacy-tv.png) and [native clip](evidence/fixed.png) show different instants. A producer-coordinate flip caught during comparison was corrected. The upper-left timecode and moving shapes confirm orientation. A unit test covers UV mapping with a nontrivial crop.
- On the settled photo, two 129-line SurfaceFlinger latency samples taken 31 seconds apart had the same hash. No additional presentation appeared in that interval.
- The system screensaver started without a launcher, decoded muted video and released its decoder after dismissal. Two separate 30-cycle runs passed on API 36. The second used the Rust range reader and disk cache. Each series contained ten cold starts, ten warm starts and ten launcher handoffs. The script compared moving pixels away from the overlay and checked zero live decoders after Home. These runs preceded final texture-coordinate, packaging and control refinements. The final bundle was smoke-tested separately.
- A forced single-decoder playlist showed video, photo, video, repeated photo, then the remaining third video URL. In a two-clip feed the old frame was held while the decoder count went from one to zero to one. On the 16 KiB tablet a two-decoder transition went from one to two to one and then zero on Home.
- Also exercised a 6144 × 4096 image, dismissal while the server stalled, touch and D-pad input, blurred and restored fullscreen focus, and HTTP 503 recovery with the clock visible. The recovered photo became ready 5.15 seconds after session start.
- A clean external copy of framework built the starter in debug and release and passed lint and three Rust tests. Both Select and touch updated the tile. Its dependency tree omits Ambient TV, networking, MediaCodec and Vulkan.

## Packaging and upgrade

The unsigned four-ABI AAB was 13,235,084 bytes. All four native libraries had 16,384-byte minimum segment alignment. Export checks and required dynamic imports against the NDK 24 stubs passed. Bundletool 1.18.3 generated 36 test APKs, all of which passed zipalign. Only libambient_tv.so is packaged as native code. A separate symbol archive and R8 mapping are available in the local artifacts folder.

| Device | Verified |
| --- | --- |
| Android 7.0 TV, API 24, x86, 4 KiB | Fixture video, installed release splits, system Settings screen saver Start now and live photo |
| Google TV, API 36, x86_64, 2 GiB | Cold and warm dreams, remote and launcher, upgrade, offline and release splits with live photo |
| Tablet, API 35, x86_64, 16 KiB | Fixture playback, dual decode, pause and resume, instrumentation, release splits and live dream |
| POCO X7 Pro | arm64-v8a launcher, touch, video, focus release, [paired Vulkan and OpenGL ES measurements](VULKAN.md) |

On the disposable API 36 TV, a local debug-signed APK generated from the old AAB updated in place to the same-signature fixture candidate. Version code changed from 40 to 41. The selected component survived. The system started the new dream before the launcher, with video ready at 354 ms in that run. The final production-identity splits subsequently installed over the test candidate and displayed a live feed photo. History tests cover independent namespaces and new history across restarts. Repeating the upgrade with populated legacy history, offline installation and the real Play signing chain remains outstanding. No existing user database was modified.

## Repeat the checks

Use the [build instructions](README.md). The fixture tools use Python 3, Pillow, ffmpeg with libx264, and adb. Run from app-next. For bundle verification supply a local bundletool JAR, the Android SDK and NDK. Use an explicit device serial. The dream and endurance drivers target disposable emulators.

```powershell
cargo fmt --all --check
cargo fmt --manifest-path framework/Cargo.toml --all --check
cargo test --locked --workspace
cargo test --locked --manifest-path framework/Cargo.toml -p runtime-core
cargo clippy --locked --workspace --all-targets -- -D warnings
$env:ANDROID_NDK_HOME = "$env:ANDROID_HOME\ndk\29.0.14206865"
cargo ndk -P 24 -t x86_64 clippy --locked -p ambient-tv --features vulkan -- -D warnings
android\gradlew.bat -p android :app:assembleDebug :app:assembleDebugAndroidTest :app:lintDebug -PambientConfig=fixture
adb -s $serial install -r android/app/build/outputs/apk/debug/app-debug.apk
adb -s $serial install -r android/app/build/outputs/apk/androidTest/debug/app-debug-androidTest.apk
adb -s $serial shell am instrument -w com.hmerritt.ambient.tv.next.test/androidx.test.runner.AndroidJUnitRunner
```

All 16 app Rust tests, three framework tests, and two bridge instrumentation tests passed. Formatting and Clippy passed. App lint reported no errors and six warnings covering version updates, landscape orientation and drawable density. Gradle also reported future incompatibilities with Gradle 10.

Run `python tools/fixtures.py` in a separate terminal. Set `.work/fixtures/mode` to video, photo, mixed, clips, large, broken, slow or offline. The server also exposes /rss. Use a fresh test install for changed playlists because successful metadata is cached for 24 hours. Keep video mode for the following cycle check.

```powershell
adb -s $serial reverse tcp:8765 tcp:8765
python tools/dream_cycles.py $serial --cycles 30
```

## Paired video benchmark

Use the two isolated test packages described above, an unlocked device, and the fixture server in video mode. Run from `app-next`. The reference fixture needs the same decoder measurement as Rust. Apply the [test-only patch](tools/reference-decode.patch) in the **isolated copy** of the Expo project after installing dependencies and configuring the reference app. It targets expo-video 58.0.14 and Media3 1.9.1. Set `$reference` to the copy containing `node_modules` and `android`.

```powershell
$patch = (Resolve-Path tools/reference-decode.patch).Path
git -C $reference apply --check $patch
git -C $reference apply $patch
& "$reference\android\gradlew.bat" -p "$reference\android" :app:assembleRelease '-PreactNativeArchitectures=arm64-v8a,x86_64'
adb -s $serial install -r "$reference\android\app\build\outputs\apk\release\app-release.apk"
android\gradlew.bat -p android :app:assembleBenchmark -PambientConfig=benchmark
adb -s $serial install -r android/app/build/outputs/apk/benchmark/app-benchmark.apk
adb -s $serial reverse tcp:8765 tcp:8765
python tools/compare.py $serial --pairs 1 --tag warmup
python tools/compare.py $serial --pairs 5 --tag video
python -m unittest discover -s tools
```

The runner alternates launch order and saves each run in `.work/<tag>/samples.json`. The final `summary.json` includes sample counts, medians and nearest-rank p95s. Missing measurements are null and excluded from aggregates. Check that both builds have a decoder sample in every pair.

- `first_decoded_ms` runs from a unique device log marker immediately before `am start -W` to the first nonempty video output buffer dequeued by the player, excluding codec configuration. Both timestamps come from logcat and the output must belong to the launched process. This includes launch and media preparation. The separate Android `launch_ms` overlaps that time.
- `first_release_ms` measures the later handoff to the surface on phones that log video buffer releases. An unpatched reference APK can supply this value but has no dequeue measurement. Neither event measures display presentation.
- `pss_kib` and `memory_kib` come from a single `dumpsys meminfo` reading seven seconds after Android returns from launch. The summary uses MiB for total PSS, graphics, Java and native heaps, code, stack, private other and system. Each category is aggregated independently. Emulator graphics accounting can be incomplete.
- The default run checks the settled color bars after sampling. Add `--poll-visible` in a separate run for the legacy `visible_upper_ms` screenshot measurement. Repeated ADB captures can perturb startup and include the fade, polling and image transfer.

## Endurance test

Stop the standalone fixture server before `python tools/soak.py $serial --hours 8`. It runs its own loopback server, switches to 503 responses for two minutes every half hour and samples the app every 30 seconds. A warm cache may satisfy all reads during an outage. Use an empty test cache at startup. The optional `--shutdown-emulator` flag is only for a dedicated disposable instance. To stop early, create `.work/stop-soak`. The run writes `.work/soak.jsonl` and then `.work/soak-summary.json`. Inspect the trend after warm-up before drawing conclusions.

## Open qualification work

The overnight run was started and its first samples verified. No eight-hour result is claimed. The optional Vulkan renderer now runs the launcher and MediaCodec workloads on the POCO. See [Vulkan comparison](VULKAN.md) for the results and reproduction steps. OpenGL ES remains the default. The tablet emulator reported no Android hardware buffer extension. Weather with real permission grants, multiple font scales, codec exhaustion on a physical low-end TV, long-stream behavior, release signing and Play delivery also remain to be qualified.
