# Ambient-TV Image Server

Server to fetch available image files from a Backblaze bucket and parse file name into a useable description.

## Routes

| Route         | Description                          |
| ------------- | ------------------------------------ |
| `/`           | Base root with info about the server |
| `/assets`     | Returns images and videos as JSON    |
| `/assets/rss` | Returns the same assets as RSS       |
| `/images`     | Returns an array of images           |
| `/images/rss` | Returns RSS feed of image items      |

## Backblaze naming conventions

This image naming convention **must** be used for this server to work properly.

```
/images/<category>/<image-name>--<image-number>.<file-extension>
```

```
/images/wallpaper/mountains--2.jpg
```

```json
The above file path will get parsed into an object similar to this

{
    "fileName": "mountains--2.jpg",
    "category": "wallpaper",
    "description": "Mountains"
}
```

## Usage

Use Node.js 24 or newer. The Docker image uses Node.js 24. The server refreshes the asset list at startup and at midnight in London.

```bash
$ npm ci
$ npm test
$ npm start
```

`npm test` uses sample Backblaze responses. Use `npm run start:watch` to restart the server when source files change.

Copy `.env.sample` to `.env` and set the Backblaze values before starting the server.

| Environment Variable | Description              |
| -------------------- | ------------------------ |
| B2_BUCKET            | Name of b2 bucket to use |
| B2_KEY_ID            | B2 API key 1             |
| B2_KEY_APPLICATION   | B2 API key 2             |
| B2_ACCESS_LINK       | B2 bucket link or cdn    |

```
app-server/.env

B2_BUCKET=
B2_KEY_ID=
B2_KEY_APPLICATION=
B2_ACCESS_LINK=
```

### Optional error reporting

The server loads Bug Catch only when both `BUGCATCH_TOKEN` and `BUGCATCH_MONGO_URI` are configured. The GeoIP override keeps its lookup API while updating the IP address parser.

`@bug-catch/server` 3.3.8 still requires the MongoDB 3.x driver. The [MongoDB SRV advisory](https://github.com/advisories/GHSA-qmhq-mh7j-xr7c) affects that version. Leave reporting disabled if you do not need it. Updating the driver requires changes to Bug Catch's connection options and collection handling.

## License

[Apache-2.0 License](LICENSE)
