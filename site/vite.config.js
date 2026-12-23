import react from "@vitejs/plugin-react";
import { defineConfig, loadEnv } from "vite";
import { VitePWA } from "vite-plugin-pwa";

export default defineConfig(({ mode }) => {
	const env = loadEnv(mode, process.cwd(), ["PUBLIC_URL", "REACT_APP_VERSION"]);

	return {
		base: env.PUBLIC_URL || "/",
		define: {
			"import.meta.env.APP_VERSION": JSON.stringify(env.REACT_APP_VERSION || "~"),
		},
		server: { port: 3000 },
		build: { outDir: "build" },
		plugins: [
			react(),
			VitePWA({
				strategies: "injectManifest",
				srcDir: "src",
				filename: "service-worker.js",
				injectRegister: "script",
				manifest: false,
				injectManifest: {
					rollupFormat: "iife",
					globPatterns: ["**/*.{js,css,html,png,ico,json}"],
				},
			}),
		],
	};
});
