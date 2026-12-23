# Ambient TV / App

## Development

### Setup

Install Bun 1.5.0 and Node.js 24.15 or newer in the 24.x line. Bun manages dependencies and runs scripts. Expo and the native build tools still use Node.js. From `app/`, run

```sh
bun install --frozen-lockfile
```

### Start

Copy `env.sample.js` to `env.js` and configure a feed. Start Metro with the ngrok tunnel.

```sh
bun run start
```

### Dependency compatibility

[Expo SDK 58](https://expo.dev/changelog/sdk-58) targets React Native 0.88. The [TV alias](https://docs.expo.dev/guides/building-for-tv/) pins `react-native-tvos` to 0.88.2-0 because Bun cannot resolve the `0.88-stable` tag through the alias. Expo skips this dependency in its version checks. Keep the TV version and Metro aligned when changing SDKs.

- Expo 58 expects React and React DOM 19.3.0, React Native Web 0.21, AsyncStorage 2.2, Gesture Handler 3.3, Reanimated 4.7.1, Worklets 0.13.3 and TypeScript 6.0.3. Expo's Metro tooling uses Babel 7.
- Bun applies the [video patch](patches/expo-video@58.0.14.patch) during installation. Android builds `expo-video` from source so the patch takes effect. The TV screensaver runs in a `DreamService` without an activity. The patch lets embedded video start there and defers the activity lookup until fullscreen or picture-in-picture needs it. Recheck both the launcher and screensaver with a mixed photo and video feed when upgrading `expo-video`.
- The RSS parser uses the maintained `@xmldom/xmldom` 0.8 API. The other overrides update matching, UUID generation and plist parsing in the build tools. Recheck them when upgrading their parent packages.

## Build

Android builds compile against SDK 37 and target SDK 36.

Build for release `.aab`

```sh
bun run android:build
```

Build for development `.apk`

```sh
bun run android:build:development
```

Build remotely for iOS or Android

```sh
bun run ios:build:remote
bun run android:build:remote
```

Run the local validation checks

```sh
bun test
bun run typecheck
bun run format:check
bun run doctor
bun run web:build
```
