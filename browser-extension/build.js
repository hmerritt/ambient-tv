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

// Chrome reserves leading underscores. Use the same names on disk and in
// both the HTML preload tags and Metro's lazy-loaded bundle URLs.
function extensionUrl(url) {
    return url.replace("/_expo/", "/expo/").replaceAll("/_", "/bundle_");
}

function rewriteExpoUrls(text) {
    return text.replace(/\/_expo\/[\w./+-]*/g, extensionUrl);
}

function copyExpoBundles(dist) {
    const bundles = path.join(dist, "_expo", "static");
    for (const file of fs.readdirSync(bundles, { recursive: true })) {
        const source = path.join(bundles, file);
        if (!fs.statSync(source).isFile()) continue;

        const url = "/_expo/static/" + file.split(path.sep).join("/");
        const target = path.join(buildDir, extensionUrl(url));
        fs.mkdirSync(path.dirname(target), { recursive: true });
        if (/\.(js|css)$/.test(file)) {
            fs.writeFileSync(target, rewriteExpoUrls(fs.readFileSync(source, "utf8")));
        } else {
            fs.copyFileSync(source, target);
        }
    }
}

function packageNewTab() {
    const dist = path.join(appDir, "dist");
    let html = rewriteExpoUrls(fs.readFileSync(path.join(dist, "index.html"), "utf8"));

    fs.rmSync(buildDir, { recursive: true, force: true });
    // Only index.html is used by the extension. Leave web routes such as
    // _sitemap.html and the hosting metadata out of the package.
    copyExpoBundles(dist);
    for (const file of ["assets", "favicon.ico"]) {
        fs.cpSync(path.join(dist, file), path.join(buildDir, file), { recursive: true });
    }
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

    for (const file of fs.readdirSync(buildDir, { recursive: true })) {
        if (path.basename(file).startsWith("_")) {
            throw new Error(`Chrome reserves paths starting with "_": ${file}`);
        }
    }
}

exportWebApp();
packageNewTab();
