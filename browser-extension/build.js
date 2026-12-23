const fs = require("node:fs");
const path = require("node:path");
const { execFileSync } = require("node:child_process");

const appDir = path.resolve(__dirname, "../app");
const buildDir = path.join(__dirname, "build");
const appEnv = path.join(appDir, "env.js");
const extensionEnv = path.join(__dirname, "env.js");

function exportWebApp() {
    const cli = require.resolve("expo/bin/cli", { paths: [appDir] });
    const settings = fs.readFileSync(extensionEnv);
    const original = fs.existsSync(appEnv) ? fs.readFileSync(appEnv) : null;

    try {
        fs.writeFileSync(appEnv, settings);
        execFileSync(process.execPath, [cli, "export", "--platform", "web"], {
            cwd: appDir,
            stdio: "inherit",
        });
    } finally {
        if (original === null) fs.rmSync(appEnv, { force: true });
        else fs.writeFileSync(appEnv, original);
    }
}

function packageNewTab() {
    const dist = path.join(appDir, "dist");
    let html = fs.readFileSync(path.join(dist, "index.html"), "utf8");

    fs.rmSync(buildDir, { recursive: true, force: true });
    fs.cpSync(dist, buildDir, { recursive: true });
    for (const file of ["icon-16.png", "icon-32.png", "icon-192.png", "manifest.json"]) {
        fs.copyFileSync(path.join(__dirname, file), path.join(buildDir, file));
    }

    // Manifest V3 blocks inline JavaScript. Run Expo Router's hydration
    // script at the same point in the document, before the deferred bundles.
    html = html.replace(/<script id="_R_">(.*?)<\/script>/s, (_, script) => {
        fs.writeFileSync(path.join(buildDir, "hydrate.js"), script);
        return '<script id="_R_" src="hydrate.js"></script>';
    });
    html = html.replace(/<title>.*?<\/title>/, "");
    html = html.replace("</head>", "<title>New Tab</title></head>");
    fs.writeFileSync(path.join(buildDir, "index.html"), html);
}

exportWebApp();
packageNewTab();
