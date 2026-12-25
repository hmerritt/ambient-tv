# Rust runtime and Android starter

The runtime exposes shared events, timing, drawing and [media interfaces](src/backend.rs). The [Apple backend](src/apple/) supports macOS and iOS with Metal. See the [Apple build guide](../apple/README.md) in the parent project. The standalone starter below targets Android.

Copy this directory as a unit. Its Cargo workspace owns the runtime and a second consumer in **starter/**. No parent project, network client, JS runtime or publishing account is needed. The sample draws one tile, changes its color and label on tap or remote Select, and sleeps between events.

## Build in a clean directory

Use JDK 17, Android SDK 37, build tools 37.0.0, platform tools, NDK 29.0.14206865 and rustup. Set ANDROID_HOME. The toolchain file requests Rust 1.94.0 and four Android targets. Install cargo-ndk once. From the copied folder on Windows run

```powershell
cargo install cargo-ndk --version 4.1.2 --locked
cargo test --locked -p runtime-core --no-default-features
cargo tree --locked --target x86_64-linux-android -p tile-example
starter\android\gradlew.bat -p starter/android :app:assembleDebug :app:lintDebug
adb -s $serial install -r starter/android/app/build/outputs/apk/debug/app-debug.apk
adb -s $serial shell am start -W -n dev.example.tiles/.MainActivity
adb -s $serial shell input keyevent KEYCODE_DPAD_CENTER
```

The sample builds all four ABIs by default. Append `-PrustAbis=x86_64` to the Gradle command to target a single emulator. To set multiple ABIs in PowerShell, quote the complete property. Gradle selects API 24 for the NDK, builds a cdylib with the locked graph and packages generated JNI libraries for each variant.

## Make your own app

1. Start by editing the copied starter. Set the application ID, namespace, version, app name and package of MainActivity in the Android project. Move the Java file to match its new package. Set permissions and Android components in the app manifest. The host module declares none.
2. Rename the Cargo package in starter/Cargo.toml and update rustPackage in starter/android/app/build.gradle. Unless you set a separate lib name, Cargo maps hyphens to underscores. Use that underscore name in both System.loadLibrary and the android.app.lib_name metadata. Keep the shared linker script specified in the package manifest. Regenerate the lockfile after changing dependencies or the package name.
3. Preserve the exact field declaration `public final Host runtime` on the NativeActivity subclass. It is read by JNI during super.onCreate. A Host subclass can provide platform services. Keep any methods looked up by name in your R8 rules. To set your own font, place the file in src/main/assets and call runtime.setFont before super.onCreate.
4. Provide a factory taking Context and returning Box<dyn App>. Invoke `runtime_core::android_app!(create)` exactly once in the final library. It exports the NativeActivity entry point, JNI_OnLoad and Surface bridge functions. A non-activity owner can call Host.attach on a valid Surface, Host.redraw on size change and Host.detach exactly once before destroying the surface. Keep the token on the UI thread.
5. Implement App::event and App::draw. Every instance gets its own elapsed-millisecond clock. Event::Active(false) means work should be cancelled and GPU handles invalidated. Restore resources when the app becomes active. The native loop serializes callbacks, window and input queue destruction, and drawing. Return Wait::Idle for static displays, Wait::Until for an absolute deadline, or Wait::Frame for animation. Worker threads can send results through a channel and call Context.wake.redraw(). Ignore stale completions using your own request IDs.

### Drawing

All rectangles and text positions use physical pixels. Convert geometry with canvas.density and text sizes with canvas.text_scale. Text anchor (0,0) puts the upper left at the given position. Use (1,1) for the lower right. Text is rasterized by Android, then cached on the GPU. For assets, call canvas.icon(id, path) before canvas.image(id, rect, alpha). For local pictures, run Context.photo on a worker and pass the resulting bitmap to canvas.upload on the graphics thread. The bitmap is consumed. Pictures use a centered cover crop. Use canvas.fill with two alpha values for vertical gradients. The Draw trait also accepts recording targets for host tests.

Keep integer image handles unique within a canvas. Use remove when a resource is no longer visible. Resources live only as long as the active window. The selected backend owns the graphics context, textures and teardown. A window change recreates these resources.

### Optional video

Enable the Cargo feature `media-codec`, include the Android project in android/media alongside android/host, and add it as an app dependency. Implement a public method on your Host subclass with this signature and retain it through shrinking.

```java
public dev.rustframe.media.Clip createVideo(int id, long token) {
    return new dev.rustframe.media.Clip(id, token);
}
```

Provide an Arc implementing media::Source for compressed bytes. Return a known size if available. read_at returns Some(0) at EOF and None on failure. cancel must wake outstanding reads without waiting for them. Calls happen on extractor threads. The source must be safe under concurrent cancellation. The framework never chooses URLs or implements feed selection.

Call canvas.play with a fresh handle, source and optional release barrier. After a wake, call video_status on each active handle. Draw the video only after Playing. Failed leaves fallback policy to the host. The built-in player loops the selected video track without audio. To save a picture while freeing a decoder, draw the video alone, call freeze, and pass the returned barrier to the next play. Draw overlays after freezing. remove stops the worker and invalidates callbacks. MediaExtractor writes compressed samples into buffers borrowed from NDK MediaCodec. On OpenGL ES, the EGL thread latches frames from SurfaceTexture. On Vulkan, an AImageReader delivers private hardware buffers for sampling.

The player uses each frame's presentation timestamp to preserve the source speed, including fractional and variable frame rates. The clock starts at the first successful surface handoff. When a stall leaves the decoder behind, the player skips late pictures and keeps future deadlines unchanged. The track duration determines the loop boundary when available. Enable `frame-stats` to log `VideoTiming` at the end of each loop and when the decoder stops. Compare `source_us` with `elapsed_us` between the first and last frame handed to the surface.

### Choosing a renderer

OpenGL ES 2 is the default. To add Vulkan, forward the `vulkan` Cargo feature to `runtime-core/vulkan` as in starter/Cargo.toml. Gradle sets ANDROID_NDK_HOME so build.rs can use the NDK's glslc to compile both shaders. For a direct cargo-ndk build, set that variable to the NDK installation directory.

Request Vulkan per window by overriding `public String renderer() { return "vulkan"; }` on your Host. The starter reads this option from the launch intent, so you can run the same tile and input handling on either backend.

```powershell
starter\android\gradlew.bat -p starter/android :app:assembleDebug -PrustFeatures=vulkan
adb -s $serial install -r starter/android/app/build/outputs/apk/debug/app-debug.apk
adb -s $serial shell am start -S -W -n dev.example.tiles/.MainActivity --es renderer vulkan
adb -s $serial logcat -d -s RustFrame:I | Select-String 'Renderer=' | Select-Object -Last 1
```

Check the actual selection in logcat. The runtime tries Vulkan 1.1 with an Android surface, FIFO swapchain and UNORM color target. A missing feature or failed device initialization selects OpenGL ES for that window. The `vulkan::adapters` probe only enumerates candidate devices. Each submitted frame retains its resources until its fence completes. A presentation semaphore belongs to its swapchain image.

Enabling `media-codec` also requires Android hardware-buffer import, sampler YCbCr conversion, foreign queue ownership and importable sync FDs for the Vulkan path. API 26 entry points are resolved at runtime to preserve API 24 support. A private decoder image stays acquired while a submitted frame or a frozen image references it. A failed import during playback reports `Status::Failed` to the app. It does not switch a running scene between graphics APIs.

The separate `frame-stats` feature buffers up to 1,536 timing samples per active interval and emits them on suspension. It is off by default. Each sample records elapsed milliseconds, draw and present wall time in microseconds, thread CPU microseconds and cumulative process CPU microseconds.

The source is licensed under Apache 2.0. See LICENSE.
