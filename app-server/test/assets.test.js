const { expect, mock, onTestFinished, spyOn, test } = require("bun:test");
const { once } = require("node:events");
const { setImmediate } = require("node:timers/promises");
const B2 = require("backblaze-b2");

process.env.B2_BUCKET = "sample";
process.env.B2_ACCESS_LINK = "https://assets.example";
process.env.B2_KEY_ID = "sample-id";
process.env.B2_KEY_APPLICATION = "sample-key";

const app = require("../lib/app");
const { startAssetRefresh } = require("../lib/controllers/assetsController");

test("serves the initial and refreshed Backblaze files as JSON and RSS", async () => {
    const photo = { fileName: "images/sea/blue-sea--1.jpg", contentType: "image/jpeg" };
    const video = { fileName: "videos/sea/waves--2.mp4", contentType: "video/mp4" };
    let files = [photo, { fileName: "notes.txt", contentType: "text/plain" }];
    onTestFinished(() => mock.restore());
    spyOn(B2.prototype, "authorize").mockResolvedValue({});
    spyOn(B2.prototype, "getBucket").mockImplementation(async ({ bucketName }) => {
        expect(bucketName).toBe("sample");
        return { data: { buckets: [{ bucketId: "bucket-id" }] } };
    });
    spyOn(B2.prototype, "listFileNames").mockImplementation(async ({ bucketId }) => {
        expect(bucketId).toBe("bucket-id");
        return { data: { files, nextFileName: null } };
    });

    const refresh = startAssetRefresh();
    onTestFinished(() => refresh.stop());
    await setImmediate(); // Let the startup refresh finish.
    expect(refresh.isActive).toBe(true);
    expect(refresh.nextDate().zoneName).toBe("Europe/London");
    expect(refresh.nextDate().toFormat("HH:mm:ss")).toBe("00:00:00");

    const server = app.listen(0, "127.0.0.1");
    onTestFinished(() => server.close());
    await once(server, "listening");
    const baseUrl = `http://127.0.0.1:${server.address().port}`;
    const root = await fetch(baseUrl);
    expect((await root.json()).description).toBe("ambient-tv app server");

    for (const asset of [photo, video]) {
        if (asset === video) {
            files = [video];
            await refresh.fireOnTick();
        }
        const link = `https://assets.example/file/sample/${asset.fileName}`;
        for (const route of ["/assets", "/images"]) {
            const response = await fetch(baseUrl + route);
            expect(response.status).toBe(200);
            expect(response.headers.get("access-control-allow-origin")).toBe("*");
            const data = await response.json();
            expect(data).toHaveLength(1);
            expect(data[0].b2).toEqual(asset);
            expect(data[0].link).toBe(link);

            const feed = await fetch(baseUrl + route + "/rss");
            expect(feed.status).toBe(200);
            expect(feed.headers.get("content-type")).toMatch(/^application\/xml/);
            expect(await feed.text()).toContain(`<link>${link}</link>`);
        }
    }
});
