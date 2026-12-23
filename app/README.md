# Ambient TV / App

## Development

### Setup

Use Node.js 24.15 or newer in the 24.x line to work on all three projects. Enable Corepack and install the locked packages from `app/`.

```sh
corepack enable
yarn install --immutable
```

### Start

Copy `env.sample.js` to `env.js` and configure a feed. Start Metro with the ngrok tunnel.

```sh
yarn start
```

### Dependency compatibility

[Expo SDK 58](https://expo.dev/changelog/sdk-58) targets React Native 0.88. Keep the [TV alias](https://docs.expo.dev/guides/building-for-tv/) and Metro on that line. Expo's version checks skip the alias, so check the installed TV version separately when changing SDKs.

- Expo 58 expects React and React DOM 19.3.0, React Native Web 0.21, AsyncStorage 2.2, Gesture Handler 3.3, Reanimated 4.7.1, Worklets 0.13.3 and TypeScript 6.0.3. Expo's Metro tooling uses Babel 7.
- Android builds `expo-video` from source so Yarn's [video patch](.yarn/patches/expo-video-npm-58.0.14-71ece57b04.patch) takes effect. The TV screensaver runs in a `DreamService` without an activity. The patch lets embedded video start there and defers the activity lookup until fullscreen or picture-in-picture needs it. Recheck both the launcher and screensaver with a mixed photo and video feed before removing or updating this patch.
- Yarn uses the maintained `@xmldom/xmldom` 0.8 API for the RSS parser. The other resolutions update matching, UUID generation and plist parsing in the build tools. Recheck them when upgrading their parent packages.

## Build

Android builds compile against SDK 37 and target SDK 36.

Build for release `.aab`

```sh
yarn android:build
```

Build for development `.apk`

```sh
yarn android:build:development
```

Build remotely for iOS or Android:

```sh
yarn ios:build:remote
yarn android:build:remote
```

Run the local validation checks:

```sh
yarn typecheck
yarn format:check
yarn doctor
yarn web:build
```
