import * as rssParser from "react-native-rss-parser";
import axios from "axios";
import moment from "moment";

import * as storage from "../storage";

const validItems = (data, rss) => {
    const items = rss ? data?.items : data;
    if (!Array.isArray(items)) return [];

    return items.filter((item) => {
        const link = rss ? item?.links?.[0]?.url : item?.link;
        return typeof link === "string" && /^https?:\/\/[^/\s?#]+/i.test(link.trim());
    });
};

export const fetchFeed = async (src, rss, signal) => {
    const key = `data--${src}`;
    const cache = await storage.get(key);
    if (signal.aborted) throw new Error("Feed request cancelled");
    if (moment().unix() < cache?.expire) {
        const items = validItems(cache.data, rss);
        if (items.length) return items;
    }

    const response = await axios.get(src, {
        responseType: rss ? "text" : "json",
        signal
    });
    if (signal.aborted) throw new Error("Feed request cancelled");
    const data = rss ? await rssParser.parse(response.data) : response.data;
    const items = validItems(data, rss);
    if (!items.length) throw new Error("No usable backgrounds in the feed");

    // Preserve the existing cache format, but never cache an empty feed.
    if (!signal.aborted) {
        const expire = moment()
            .add(rss ? 2 : 24, "h")
            .unix();
        await storage.set(key, { data, expire });
    }
    return items;
};
