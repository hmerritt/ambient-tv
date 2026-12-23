// Run against a disposable API 36 TV emulator with a video-only test feed.
// Usage: node test/android-dream.mjs emulator-5554 30
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { setTimeout as wait } from "node:timers/promises";

const [, , serial, count = "3"] = process.argv;
const pkg = "com.hmerritt.ambient.tv";
assert.match(serial ?? "", /^emulator-\d+$/, "Specify the test emulator serial");
assert.match(count, /^[1-9]\d*$/);
const adb = (...args) =>
    execFileSync("adb", ["-s", serial, ...args], { timeout: 20000, maxBuffer: 48 << 20 });
const shell = (...args) =>
    adb("shell", ...args)
        .toString()
        .trim();
assert.equal(shell("getprop ro.kernel.qemu"), "1");
assert.equal(shell("getprop ro.build.version.sdk"), "36");
assert.ok(shell("settings get secure screensaver_components").includes(pkg + "/"));

const status = () => {
    const pid = shell("pidof " + pkg + " || true");
    assert.ok(pid, "Ambient TV exited. Inspect AndroidRuntime in logcat.");
    const logs = adb(
        "logcat",
        "-d",
        "--pid=" + pid,
        "-s",
        "ReactNativeJS:I",
        "AndroidRuntime:E",
        "ExoPlayerImpl:I"
    ).toString();
    assert.doesNotMatch(logs, /FATAL EXCEPTION|current activity is no longer available/i);
    const starts = logs.match(/ExoPlayerImpl: Init/g)?.length ?? 0;
    const releases = logs.match(/ExoPlayerImpl: Release/g)?.length ?? 0;
    return { pid, starts, live: starts - releases };
};

// Compare the middle of two raw frames after the fade, away from the clock and credits.
const frame = () => {
    assert.ok(shell("dumpsys dreams").includes(pkg + ".AmbientDreamService"));
    const pixels = adb("exec-out", "screencap");
    const width = pixels.readUInt32LE(0);
    const height = pixels.readUInt32LE(4);
    assert.equal(pixels.length, 16 + width * height * 4, "Expected a 32-bit display");
    return pixels.subarray(16 + width * height, 16 + 3 * width * height);
};

const home = () => shell("input keyevent KEYCODE_HOME");
home();
shell("am force-stop " + pkg);
try {
    for (let cycle = 1; cycle <= Number(count); cycle++) {
        if (cycle % 3 === 0) {
            shell("am start -W -n " + pkg + "/.MainActivity");
            await wait(1500);
            home();
            await wait(1000);
            assert.equal(status().live, 0, "Hidden launcher retained a player");
        }
        // IDreamManager.dream() on the API 36 Google TV user image.
        shell("service call dreams 1");
        await wait(1500);
        for (let attempt = 0; attempt < 12 && !status().live; attempt++) await wait(500);
        const active = status();
        assert.equal(active.live, 1, "Expected one video player. Check the test feed.");
        await wait(4500);
        const first = frame();
        await wait(750);
        assert.ok(!first.equals(frame()), "Video did not advance");
        home();
        await wait(1000);
        const stopped = status();
        assert.equal(stopped.pid, active.pid);
        assert.equal(stopped.starts, active.starts);
        assert.equal(stopped.live, 0, "Player still active after Home");
        console.log("Passed dream cycle", cycle);
    }
} finally {
    home();
}
