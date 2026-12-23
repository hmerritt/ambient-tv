import React, { useEffect, useRef } from "react";
import { AppState, Platform } from "react-native";
import { useDispatch, useSelector } from "react-redux";

import env from "@/env";
import {
    backgroundFailed,
    backgroundSelected,
    nextBackground,
    slideshowFocusChanged
} from "@/state/reducers/bgImageReducer";
import { recordEvent, recordSessionTimeSpent } from "@/utils/analytics";
import { isVideo } from "@/utils/assets";
import { getNewBackground } from "@/utils/imageMethods";

import BackgroundAsset from "./BackgroundAsset";

const interval = (env.IMAGE_TIMER || 120) * 1000;
const loadTimeout = 15000;

const BGSlideshow = ({ interactive }) => {
    const dispatch = useDispatch();
    const { focused, attempt, loading, pending, current, previous } = useSelector(
        (state) => state.bgImage
    );
    const backgroundsSeen = useRef(0);

    useEffect(() => {
        // The dream resumes the shared React host. Only the launcher gets window focus.
        if (!interactive || Platform.OS !== "android") return;
        const blur = AppState.addEventListener("blur", () =>
            dispatch(slideshowFocusChanged(false))
        );
        const focus = AppState.addEventListener("focus", () =>
            dispatch(slideshowFocusChanged(true))
        );
        return () => {
            blur.remove();
            focus.remove();
        };
    }, [dispatch, interactive]);

    useEffect(() => {
        if (!focused) return;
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
    }, [focused, attempt, loading, current, dispatch]);

    // Release the hidden video player, but keep a loaded photo mounted.
    if (!focused && isVideo(current?.src)) return null;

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
