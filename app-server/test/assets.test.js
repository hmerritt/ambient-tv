const assert = require("node:assert/strict");
const { once } = require("node:events");
const { setImmediate } = require("node:timers/promises");
const { test } = require("node:test");
const B2 = require("backblaze-b2");

process.env.B2_BUCKET = "sample";
process.env.B2_ACCESS_LINK = "https://assets.example";
delete process.env.BUGCATCH_TOKEN;

const app = require("../lib/app");
const { startAssetRefresh } = require("../lib/controllers/assetsController");

test("serves the initial and refreshed Backblaze files as JSON and RSS", async (t) => {
    const photo = { fileName: "images/sea/blue-sea--1.jpg", contentType: "image/jpeg" };
    const video = { fileName: "videos/sea/waves--2.mp4", contentType: "video/mp4" };
    let files = [photo, { fileName: "notes.txt", contentType: "text/plain" }];
    t.mock.method(B2.prototype, "authorize", async () => {});
    t.mock.method(B2.prototype, "getBucket", async ({ bucketName }) => {
        assert.equal(bucketName, "sample");
        return { data: { buckets: [{ bucketId: "bucket-id" }] } };
    });
    t.mock.method(B2.prototype, "listFileNames", async ({ bucketId }) => {
        assert.equal(bucketId, "bucket-id");
        return { data: { files, nextFileName: null } };
    });

    const refresh = startAssetRefresh();
    t.after(() => refresh.stop());
    await setImmediate(); // Let the startup refresh finish.
    assert.equal(refresh.isActive, true);
    assert.equal(refresh.nextDate().zoneName, "Europe/London");
    assert.equal(refresh.nextDate().toFormat("HH:mm:ss"), "00:00:00");

    const server = app.listen(0, "127.0.0.1");
    t.after(() => server.close());
    await once(server, "listening");
    const baseUrl = `http://127.0.0.1:${server.address().port}`;
    const root = await fetch(baseUrl);
    assert.equal((await root.json()).description, "ambient-tv app server");

    for (const asset of [photo, video]) {
        if (asset === video) {
            files = [video];
            await refresh.fireOnTick();
        }
        const link = `https://assets.example/file/sample/${asset.fileName}`;
        for (const route of ["/assets", "/images"]) {
            const response = await fetch(baseUrl + route);
            assert.equal(response.status, 200);
            assert.equal(response.headers.get("access-control-allow-origin"), "*");
            const data = await response.json();
            assert.equal(data.length, 1);
            assert.deepEqual(data[0].b2, asset);
            assert.equal(data[0].link, link);

            const feed = await fetch(baseUrl + route + "/rss");
            assert.equal(feed.status, 200);
            assert.match(feed.headers.get("content-type"), /^application\/xml/);
            assert.ok((await feed.text()).includes(`<link>${link}</link>`));
        }
    }
});
