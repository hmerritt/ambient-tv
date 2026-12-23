# Ambient TV privacy site

Use Node.js 24.15 or newer in the 24.x line. Run these commands from `site/` after enabling Corepack.

```sh
yarn install --immutable
yarn dev
```

Vite serves the site at [localhost:3000](http://localhost:3000). `yarn start` runs the same development server.

## Check and deploy

- Run `yarn test` for a single Vitest run, `yarn test:watch` while editing or `yarn test:coverage` for coverage.
- Run `yarn build` and deploy the contents of `build/`. Set `PUBLIC_URL` to the base path when hosting under a subdirectory. Set `REACT_APP_VERSION` to label the build in the browser console.
- Run `yarn preview` to check the production build. Load the page once, wait for `service-worker.js` to activate, then reload offline. Check that the privacy text, styles and logo still appear.

## Dependency compatibility

Vite 8 declares support for Sass 1.x. Keep Sass on the latest 1.x release until Vite supports Sass 2. The Workbox resolution updates the file matcher used to build the offline cache. Check the generated list of cached files when upgrading Workbox.
