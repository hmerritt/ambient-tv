import { clientsClaim } from "workbox-core";
import { ExpirationPlugin } from "workbox-expiration";
import { precacheAndRoute, createHandlerBoundToURL } from "workbox-precaching";
import { registerRoute } from "workbox-routing";
import { StaleWhileRevalidate } from "workbox-strategies";

clientsClaim();

// Vite injects the production assets here.
precacheAndRoute(self.__WB_MANIFEST);

// Serve the cached page for navigation, excluding internal paths and files.
const fileExtensionRegexp = new RegExp("/[^/?]+\\.[^/]+$");
registerRoute(
	({ request, url }) =>
		request.mode === "navigate" &&
		!url.pathname.startsWith("/_") &&
		!fileExtensionRegexp.test(url.pathname),
	createHandlerBoundToURL(new URL("index.html", self.registration.scope).href)
);

registerRoute(
	({ url }) =>
		url.origin === self.location.origin && url.pathname.endsWith(".png"),
	new StaleWhileRevalidate({
		cacheName: "images",
		plugins: [new ExpirationPlugin({ maxEntries: 50 })],
	})
);

// This allows the web app to trigger skipWaiting via
// registration.waiting.postMessage({type: 'SKIP_WAITING'})
self.addEventListener("message", (event) => {
	if (event.data && event.data.type === "SKIP_WAITING") {
		self.skipWaiting();
	}
});
