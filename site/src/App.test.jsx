// @vitest-environment jsdom
import { act } from "react";
import { createRoot } from "react-dom/client";
import { expect, test } from "vitest";
import App from "./App";

test("renders the privacy policy and device permissions", async () => {
	const container = document.createElement("div");
	const root = createRoot(container);
	await act(() => root.render(<App />));

	expect(container.querySelector("header h1").textContent).toBe("Ambient TV");
	expect(container.querySelector("h2").textContent).toBe("Privacy Policy");
	expect([...container.querySelectorAll("section h3")].map(h => h.textContent))
		.toEqual(["What data we collect", "Device permissions"]);
	await act(() => root.unmount());
});
