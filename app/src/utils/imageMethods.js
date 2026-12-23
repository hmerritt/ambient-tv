import Chance from "chance";

import env from "@/env";

import * as storage from "./storage";
import { isVideo } from "./assets";
import { fetchFeed } from "./fetch/fetchFeed";

const chance = new Chance();

export const getNewBackground = async (currentSrc, signal, photosOnly = false) => {
    const rss = !["appserver", "appServer", "app-server"].includes(env.FETCH_METHOD);
    const src = rss ? env.RSS_URL : env.APP_SERVER_URL + "/assets";
    const items = await fetchFeed(src, rss, signal);
    if (signal.aborted) throw new Error("Background request cancelled");
    const linkOf = (item) => (rss ? item.links[0].url : item.link).trim();

    // Exclude the current item from this draw only, even when starting a new round.
    const eligible = photosOnly ? items.filter((item) => !isVideo(linkOf(item))) : items;
    if (!eligible.length) throw new Error("No photos available");
    const alternatives = eligible.filter((item) => linkOf(item) !== currentSrc);
    if (!alternatives.length) return { src: currentSrc };

    const key = `seen--${src}`;
    let seen = (await storage.get(key)) || {};
    let choices = alternatives.filter((item) => !seen[linkOf(item)]);
    if (!choices.length) {
        seen = {};
        choices = alternatives;
    }

    // Prefer one decoder during crossfades without skipping unseen clips in a round.
    if (isVideo(currentSrc)) {
        const photos = choices.filter((item) => !isVideo(linkOf(item)));
        if (photos.length) choices = photos;
    }

    const item = chance.pickone(choices);
    const link = linkOf(item);
    if (!signal.aborted) await storage.set(key, { ...seen, [link]: true });

    if (!rss) return { ...item, src: link, method: "app-server" };
    return {
        src: link,
        method: "rss",
        category: "",
        description: item.description || "",
        attribution: item.authors?.[0]?.name || ""
    };
};
