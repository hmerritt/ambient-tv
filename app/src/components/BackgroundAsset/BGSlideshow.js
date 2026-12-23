import React, { useEffect, useRef } from "react";
import { useDispatch, useSelector } from "react-redux";

import env from "@/env";
import {
    backgroundFailed,
    backgroundSelected,
    nextBackground
} from "@/state/reducers/bgImageReducer";
import { recordEvent, recordSessionTimeSpent } from "@/utils/analytics";
import { isVideo } from "@/utils/assets";
import { getNewBackground } from "@/utils/imageMethods";

import BackgroundAsset from "./BackgroundAsset";

const interval = (env.IMAGE_TIMER || 120) * 1000;
const loadTimeout = 15000;

const BGSlideshow = () => {
    const dispatch = useDispatch();
    const { focused, attempt, loading, pending, current, previous, photosOnly } =
        useSelector((state) => state.bgImage);
    const backgroundsSeen = useRef(0);
    const finishingFade = loading && !!previous;

    useEffect(() => {
        // Let the outgoing layer unmount before a skip starts another media load.
        if (!focused || finishingFade) return;
        if (!loading) {
            const retry = !current && attempt === 0;
            const delay = retry ? 5000 : interval;
            const timer = setTimeout(() => {
                dispatch(nextBackground());
                if (!current) return;
                backgroundsSeen.current++;
                recordEvent("image/view");
                recordSessionTimeSpent(backgroundsSeen.current * (interval / 1000));
            }, delay);
            return () => clearTimeout(timer);
        }

        // One deadline covers fetching the feed and displaying the first frame.
        const controller = new AbortController();
        const { signal } = controller;
        const fail = () => dispatch(backgroundFailed(attempt));
        const timer = setTimeout(fail, loadTimeout);

        const load = async () => {
            try {
                const background = await getNewBackground(
                    current?.src,
                    signal,
                    photosOnly
                );
                if (!signal.aborted)
                    dispatch(backgroundSelected({ attempt, background }));
            } catch {
                if (!signal.aborted) fail();
            }
        };

        // Coalesce repeated remote presses before allocating a decoder or fetching a photo.
        const start = current ? setTimeout(load, 300) : null;
        if (!current) load();

        return () => {
            clearTimeout(start);
            clearTimeout(timer);
            controller.abort();
        };
    }, [focused, finishingFade, attempt, loading, current, photosOnly, dispatch]);

    // Release the hidden video player, but keep a loaded photo mounted.
    if (!focused && isVideo(current?.src)) return null;

    return (
        <>
            {[previous, current, pending].filter(Boolean).map((item) => (
                <BackgroundAsset
                    key={item.renderId}
                    background={item}
                    current={item === current}
                    focused={focused}
                    finishingFade={finishingFade}
                />
            ))}
        </>
    );
};

export default BGSlideshow;
