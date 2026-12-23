import { beforeEach, expect, mock, onTestFinished, setSystemTime, test } from "bun:test";

import reducer, {
    backgroundFailed,
    backgroundReady,
    backgroundSelected,
    fadeFinished,
    nextBackground,
    slideshowFocusChanged
} from "../src/state/reducers/bgImageReducer";

const env = { APP_SERVER_URL: "https://example.org", RSS_URL: "https://example.org/rss" };
const cache = new Map();
const get = mock();
const requestPermission = mock(async () => ({ granted: true }));
const getPosition = mock(async () => ({ coords: { latitude: 51, longitude: 0 } }));
mock.module("@/env", () => ({ default: env }));
mock.module("axios", () => ({ default: { get } }));
mock.module("react-native", () => ({ Platform: { OS: "web" } }));
mock.module("expo-location", () => ({
    Accuracy: { Lowest: 1 },
    getForegroundPermissionsAsync: async () => ({ granted: true }),
    requestForegroundPermissionsAsync: requestPermission,
    getLastKnownPositionAsync: async () => null,
    getCurrentPositionAsync: getPosition
}));
mock.module("../src/utils/storage", () => ({
    get: (key) => cache.get(key),
    set: (key, value) => cache.set(key, value)
}));

const { getNewBackground } = await import("../src/utils/imageMethods");
const { getLocation } = await import("../src/utils/location");
const { getWeather } = await import("../src/utils/weather");
const select = (src) => getNewBackground(src, new AbortController().signal);
const beach = "https://example.org/beach.jpg";
const hills = "https://example.org/hills.mp4";

beforeEach(() => {
    cache.clear();
    get.mockReset();
    requestPermission.mockClear();
    getPosition.mockClear();
    env.FETCH_METHOD = "app-server";
});

test("the screensaver never prompts or requests a fresh position", async () => {
    expect(await getLocation(false)).toBeNull();
    expect(requestPermission).not.toHaveBeenCalled();
    expect(getPosition).not.toHaveBeenCalled();
});

test("a browser tab can get weather with permission and no saved position", async () => {
    expect((await getLocation(true)).coords.latitude).toBe(51);
    expect(getPosition).toHaveBeenCalledTimes(1);
});

test("weather uses the remaining cache lifetime and refreshes at expiry", async () => {
    const start = Date.UTC(2026, 0, 1);
    const fourHours = 4 * 60 * 60 * 1000;
    const position = { coords: { latitude: 51, longitude: 0 } };
    const read = () => getWeather(position, new AbortController().signal);
    const reading = (temp) => ({ data: { main: { temp }, weather: [{ icon: "01d" }] } });
    get.mockResolvedValueOnce(reading(15)).mockResolvedValueOnce(reading(17));
    onTestFinished(() => setSystemTime());

    setSystemTime(start);
    const first = await read();
    expect(first.expiresAt).toBe(start + fourHours);
    setSystemTime(start + fourHours - 1);
    expect(await read()).toEqual(first);
    expect(get).toHaveBeenCalledTimes(1);
    setSystemTime(start + fourHours);
    expect((await read()).temp).toBe(17);
    expect(get).toHaveBeenCalledTimes(2);
});

test("only a ready background replaces the visible photo and credit", () => {
    const choose = (attempt, src) =>
        backgroundSelected({ attempt, background: { src, attribution: src } });

    let state = reducer(undefined, choose(0, beach));
    expect(state.current).toBeNull();
    state = reducer(state, backgroundReady(0));
    const visible = state.current;

    for (let attempt = 1; attempt <= 4; attempt++) {
        state = reducer(state, nextBackground());
        state = reducer(state, choose(attempt, hills));
        state = reducer(state, backgroundFailed(attempt));
        state = reducer(state, backgroundReady(attempt));
        expect(state.pending).toBeNull();
        expect(state.current).toBe(visible);
    }

    state = reducer(state, nextBackground());
    state = reducer(state, choose(5, hills));
    state = reducer(state, nextBackground());
    state = reducer(state, choose(6, hills));
    expect(reducer(state, backgroundReady(5))).toBe(state);
    expect(reducer(state, backgroundFailed(5))).toBe(state);

    state = reducer(state, backgroundReady(6));
    expect(state.previous).toBe(visible);
    expect(state.current.attribution).toBe(hills);
    expect(reducer(state, fadeFinished(6)).previous).toBeNull();
});

test("a hidden launcher ignores refreshes while the screensaver can load", () => {
    const selectBeach = backgroundSelected({ attempt: 0, background: { src: beach } });
    let launcher = reducer(undefined, selectBeach);
    launcher = reducer(launcher, backgroundReady(0));
    const visible = launcher.current;
    launcher = reducer(launcher, slideshowFocusChanged(false));
    expect(reducer(launcher, nextBackground())).toBe(launcher);

    const dream = reducer(undefined, selectBeach);
    expect(reducer(dream, backgroundReady(0)).current.src).toBe(beach);

    launcher = reducer(launcher, slideshowFocusChanged(true));
    expect(launcher.current).toBe(visible);
    expect(launcher.loading).toBe(false);
    expect(reducer(launcher, nextBackground()).loading).toBe(true);
});

test("losing focus discards an unfinished load and ignores its late callbacks", () => {
    const selectVideo = backgroundSelected({ attempt: 0, background: { src: hills } });
    let state = reducer(undefined, selectVideo);
    state = reducer(state, slideshowFocusChanged(false));
    expect(state.pending).toBeNull();
    state = reducer(state, slideshowFocusChanged(true));
    expect(state.loading).toBe(true);
    expect(reducer(state, selectVideo)).toBe(state);
    expect(reducer(state, backgroundReady(0))).toBe(state);
    expect(reducer(state, backgroundFailed(0))).toBe(state);
});

for (const method of ["rss", "app-server"]) {
    const rss = method === "rss";
    const url = rss ? env.RSS_URL : env.APP_SERVER_URL + "/assets";
    const feed = (links) => ({
        data: rss
            ? `<rss version="2.0"><channel>${links.map((link) => `<item><link>${link}</link></item>`).join("")}</channel></rss>`
            : links.map((link) => ({ link }))
    });

    test(`${method} bypasses cached empty feeds and retries invalid responses`, async () => {
        env.FETCH_METHOD = method;
        cache.set(`data--${url}`, {
            data: rss ? { items: [{}] } : [],
            expire: Date.now() / 1000 + 3600
        });
        get.mockResolvedValueOnce(feed([" "])).mockResolvedValueOnce(feed([beach]));
        await expect(select()).rejects.toThrow();
        expect((await select()).src).toBe(beach);
        expect((await select(beach)).src).toBe(beach);
        expect(get).toHaveBeenCalledTimes(2);
    });

    test(`${method} avoids consecutive repeats across rounds`, async () => {
        env.FETCH_METHOD = method;
        get.mockResolvedValue(feed(["", beach, hills]));
        let current = (await select()).src;
        for (let i = 0; i < 5; i++) {
            const next = await select(current);
            expect(next.src).toBe(current === beach ? hills : beach);
            current = next.src;
        }
        expect(get).toHaveBeenCalledTimes(1);
    });
}
