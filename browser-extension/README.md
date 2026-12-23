# Ambient TV browser extension

1. Install Bun 1.5.0 and Node.js 24.15 or newer in the 24.x line. Run `bun install --frozen-lockfile` from `app/`.
2. In `browser-extension/`, copy `env.sample.js` to `env.js` and configure the feed.
3. Run `node build.js` from this directory.
4. Load the unpacked `build/` directory in Chromium, or select `build/manifest.json` as a temporary add-on in Firefox.

The script temporarily replaces `app/env.js` for the web export and restores it when the export finishes or fails. Avoid running a separate app build at the same time.

The extension packages Expo Router's startup script as `hydrate.js` because Manifest V3 blocks inline JavaScript. Open a new tab and check that it shows the slideshow and clock without script policy errors.
