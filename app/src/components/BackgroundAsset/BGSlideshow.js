import React, { useEffect, useRef } from "react";
import { useDispatch, useSelector } from "react-redux";

import env from "@/env";
import {
    backgroundFailed,
    backgroundSelected,
    nextBackground
} from "@/state/reducers/bgImageReducer";
import { recordEvent, recordSessionTimeSpent } from "@/utils/analytics";
import { getNewBackground } from "@/utils/imageMethods";

import BackgroundAsset from "./BackgroundAsset";

const interval = (env.IMAGE_TIMER || 120) * 1000;
const loadTimeout = 15000;

const BGSlideshow = () => {
    const dispatch = useDispatch();
    const { attempt, loading, pending, current, previous } = useSelector(
        (state) => state.bgImage
    );
    const backgroundsSeen = useRef(0);

    useEffect(() => {
        if (!loading) {
            const retry = !current && attempt === 0;
            const delay = retry ? 5000 : interval;
            const timer = setTimeout(() => {
                dispatch(nextBackground());
                if (retry) return;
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

        getNewBackground(current?.src, signal)
            .then((background) => {
                if (signal.aborted) return;
                dispatch(backgroundSelected({ attempt, background }));
            })
            .catch(() => {
                if (!signal.aborted) fail();
            });

        return () => {
            clearTimeout(timer);
            controller.abort();
        };
    }, [attempt, loading, current, dispatch]);

    return (
        <>
            {[previous, current, pending].filter(Boolean).map((item) => (
                <BackgroundAsset
                    key={item.renderId}
                    background={item}
                    current={item === current}
                />
            ))}
        </>
    );
};

export default BGSlideshow;
