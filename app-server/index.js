require("dotenv").config({ quiet: true });

const server = require("./lib/app");
const { startAssetRefresh } = require("./lib/controllers/assetsController");

startAssetRefresh();
const port = process.env.PORT || 5000;
server.listen(port, () => {
    console.log(`\n=== API listening on port ${port} ===\n`);
});
