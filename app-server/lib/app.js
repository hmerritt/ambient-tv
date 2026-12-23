const express = require("express");
const cors = require("cors");

const pkg = require("../package.json");
const assetsRoute = require("./routes/assetsRoute");

const server = express();

server.use(cors());
server.use(express.json());

server.use("/images", assetsRoute); // @Legacy
server.use("/assets", assetsRoute);

// Base root welcome message
server.get("/", (req, res) => {
    res.json({
        message: "hello, world!",
        description: "ambient-tv app server",
        links: { repo: "https://github.com/hmerritt/ambient-tv" },
        routes: ["/", "/images", "/images/rss"],
        version: pkg.version,
    });
});

// Fallback server error message
server.use((err, req, res, next) => {
    console.log(err);
    res.status(500).json({
        message: "somthing went wrong",
    });
});

module.exports = server;
