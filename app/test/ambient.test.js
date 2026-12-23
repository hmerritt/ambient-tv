import {
    beforeEach,
    expect,
    mock,
    onTestFinished,
    setSystemTime,
    spyOn,
    test
} from "bun:test";

import reducer, {
    backgroundFailed,
    backgroundReady,
    backgroundSelected,
    fadeFinished,
    nextBackground,
    slideshowFocusChanged,
    videoFailed
} from "../src/state/reducers/bgImageReducer";

const env = { APP_SERVER_URL: "https://example.org", RSS_URL: "https://example.org/rss" };
const cache = new Map();
const get = mock();
const createVideoPlayer = mock();
const platform = { OS: "web" };
const requestPermission = mock(async () => ({ granted: true }));
const getPosition = mock(async () => ({ coords: { latitude: 51, longitude: 0 } }));
mock.module("@/env", () => ({ default: env }));
mock.module("axios", () => ({ default: { get } }));
mock.module("react-native", () => ({ Platform: platform }));
mock.module("expo-video", () => ({ createVideoPlayer }));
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
const { openBackgroundVideo } =
    await import("../src/components/BackgroundAsset/videoPlayback");
const select = (src) => getNewBackground(src, new AbortController().signal);
const beach = "https://example.org/beach.jpg";
const hills = "https://example.org/hills.mp4";

beforeEach(() => {
    cache.clear();
    get.mockReset();
    createVideoPlayer.mockReset();
    platform.OS = "web";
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

const choose = (attempt, src) => backgroundSelected({ attempt, background: { src } });
const ready = (state, attempt, src) =>
    reducer(reducer(state, choose(attempt, src)), backgroundReady(attempt));

test("a skip mid-fade never mounts three layers or drops the new one on a late callback", () => {
    let state = ready(undefined, 0, beach);
    state = ready(reducer(state, nextBackground()), 1, hills);
    expect(state.previous.src).toBe(beach);
    state = reducer(state, nextBackground());
    expect(reducer(state, choose(2, beach))).toBe(state);
    state = reducer(reducer(state, fadeFinished(1)), choose(2, beach));
    expect(state.previous).toBeNull();
    expect(state.current.src).toBe(hills);
    expect(state.pending.src).toBe(beach);
    state = reducer(state, backgroundReady(2));
    expect(reducer(state, fadeFinished(1))).toBe(state);
    expect(reducer(state, videoFailed({ renderId: 1, unavailable: true }))).toBe(state);
});

test("blur invalidates an outstanding feed even before an asset was selected", () => {
    let state = reducer(undefined, slideshowFocusChanged(false));
    state = reducer(state, slideshowFocusChanged(true));
    expect(reducer(state, choose(0, hills))).toBe(state);
    expect(reducer(state, backgroundFailed(0))).toBe(state);
    expect(state.loading).toBe(true);
});

test("a throwing player factory falls back once and preserves the last photo", () => {
    platform.OS = "android";
    const warning = spyOn(console, "warn").mockImplementation(() => {});
    onTestFinished(() => warning.mockRestore());
    createVideoPlayer.mockImplementation(() => {
        throw new Error("The current activity is no longer available");
    });
    const photo = ready(undefined, 0, beach);
    let state = reducer(reducer(photo, nextBackground()), choose(1, hills));
    const video = openBackgroundVideo(hills, (failure) => {
        state = reducer(state, videoFailed({ renderId: 1, ...failure }));
    });
    expect(video).toBeNull();
    expect(warning).toHaveBeenCalledTimes(1);
    expect(state.photosOnly).toBe(true);
    expect(state.current).toBe(photo.current);
    expect(state.pending).toBeNull();
    expect(state.loading).toBe(false);
    expect(reducer(undefined, choose(0, hills)).photosOnly).toBe(false);
});

test("a video error during a new load invalidates the old selection and its deadline", () => {
    let state = ready(undefined, 0, hills);
    state = reducer(reducer(state, nextBackground()), choose(1, beach));
    state = reducer(state, videoFailed({ renderId: 0, unavailable: false }));
    expect(state.loading).toBe(true);
    expect(state.pending).toBeNull();
    expect(reducer(state, backgroundReady(1))).toBe(state);
    expect(reducer(state, backgroundFailed(1))).toBe(state);
    expect(ready(state, state.attempt, beach).current.src).toBe(beach);
});

test("a failed video remount retries with photos and stops loading on a video-only feed", () => {
    let state = ready(undefined, 0, hills);
    state = reducer(state, slideshowFocusChanged(false));
    state = reducer(state, slideshowFocusChanged(true));
    const failure = videoFailed({ renderId: 0, unavailable: true });
    state = reducer(state, failure);
    expect(state.current).toBeNull();
    expect(state.photosOnly).toBe(true);
    expect(state.loading).toBe(true);
    expect(reducer(state, failure)).toBe(state);
    expect(reducer(state, backgroundReady(0))).toBe(state);
    expect(reducer(state, backgroundFailed(state.attempt)).loading).toBe(false);
});

test("a stream error after first frame restores the last photo without disabling video", () => {
    let state = ready(undefined, 0, beach);
    state = ready(reducer(state, nextBackground()), 1, hills);
    state = reducer(state, videoFailed({ renderId: 1, unavailable: false }));
    expect(state.current.src).toBe(beach);
    expect(state.previous).toBeNull();
    expect(state.photosOnly).toBe(false);
});

test("Android playback bounds buffering, starts cached video and ignores events after release", () => {
    platform.OS = "android";
    const remove = mock();
    const player = {
        addListener: mock(() => ({ remove })),
        status: "readyToPlay",
        play: mock(),
        release: mock()
    };
    createVideoPlayer.mockReturnValueOnce(player);
    const fail = mock();
    const video = openBackgroundVideo(hills, fail);
    expect(player.bufferOptions.maxBufferBytes).toBe(8 * 1024 * 1024);
    expect(player.bufferOptions.preferredForwardBufferDuration).toBe(8);
    expect(player.play).toHaveBeenCalledTimes(1);
    const listener = player.addListener.mock.calls[0][1];
    listener({ status: "error" });
    expect(fail).toHaveBeenCalledWith({ unavailable: false });
    video.close();
    expect(remove).toHaveBeenCalledTimes(1);
    expect(player.release).toHaveBeenCalledTimes(1);
    listener({ status: "error" });
    expect(fail).toHaveBeenCalledTimes(1);
});

test("cancelling while reading the cache prevents a new network request", async () => {
    const controller = new AbortController();
    const selection = getNewBackground(null, controller.signal);
    controller.abort();
    await expect(selection).rejects.toThrow("cancelled");
    expect(get).not.toHaveBeenCalled();
});

test("an aborted network response cannot replace cached feed or selection history", async () => {
    const controller = new AbortController();
    get.mockImplementationOnce(async (_, { signal }) => {
        expect(signal).toBe(controller.signal);
        controller.abort();
        return { data: [{ link: beach }] };
    });
    await expect(getNewBackground(null, controller.signal)).rejects.toThrow("cancelled");
    expect(cache.size).toBe(0);
});

test("a mixed feed puts a photo between clips while preserving unseen videos", async () => {
    const city = "https://example.org/city.mp4";
    get.mockResolvedValueOnce({ data: [beach, hills, city].map((link) => ({ link })) });
    cache.set("seen--" + env.APP_SERVER_URL + "/assets", { [hills]: true });
    expect((await select(hills)).src).toBe(beach);
    expect((await select(beach)).src).toBe(city);
});

for (const method of ["rss", "app-server"]) {
    const rss = method === "rss";
    const url = rss ? env.RSS_URL : env.APP_SERVER_URL + "/assets";
    const feed = (links) => ({
        data: rss
            ? `<rss version="2.0"><channel>${links.map((link) => `<item><link>${link}</link></item>`).join("")}</channel></rss>`
            : links.map((link) => ({ link }))
    });

    test(`${method} filters video URLs on fallback and rejects video-only feeds`, async () => {
        env.FETCH_METHOD = method;
        const photos = () => getNewBackground(null, new AbortController().signal, true);
        const videos = [hills, "https://example.org/loop.MP4?token=1"];
        get.mockResolvedValueOnce(feed(videos)).mockResolvedValueOnce(
            feed([...videos, beach])
        );
        await expect(photos()).rejects.toThrow("No photos");
        cache.clear();
        expect((await photos()).src).toBe(beach);
        expect((await select(hills)).src).toBe(videos[1]);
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
