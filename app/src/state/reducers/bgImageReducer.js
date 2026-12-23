import { createSlice } from "@reduxjs/toolkit";

import { isVideo } from "@/utils/assets";

const slideshow = createSlice({
    name: "bgImage",
    initialState: {
        showControls: false,
        focused: true,
        photosOnly: false,
        attempt: 0,
        loading: true,
        pending: null,
        current: null,
        previous: null
    },
    reducers: {
        controlsToggle(state, { payload }) {
            state.showControls = payload ?? !state.showControls;
        },
        slideshowFocusChanged(state, { payload: focused }) {
            if (focused === state.focused) return;
            state.focused = focused;
            if (focused) return;
            state.showControls = false;
            state.previous = null;
            if (state.loading) {
                // Invalidate both the in-flight feed and any unmounted media.
                state.attempt++;
                state.pending = null;
            }
        },
        nextBackground(state) {
            if (!state.focused) return;
            state.attempt++;
            state.loading = true;
            state.pending = null;
        },
        backgroundSelected(state, { payload: { attempt, background } }) {
            if (
                !state.focused ||
                attempt !== state.attempt ||
                !state.loading ||
                state.previous
            )
                return;
            if (background.src === state.current?.src) {
                // A single-item feed can stay on screen without another fade.
                state.loading = false;
                return;
            }
            state.pending = { ...background, renderId: attempt };
        },
        backgroundFailed(state, { payload: attempt }) {
            if (!state.focused || attempt !== state.attempt || !state.loading) return;
            state.pending = null;
            state.loading = false;
        },
        videoFailed(state, { payload: { renderId, unavailable } }) {
            if (!state.focused) return;
            const current = state.current?.renderId === renderId;
            if (!current && state.pending?.renderId !== renderId) return;

            if (unavailable) {
                // A player construction failure applies to this scene, not just one URL.
                state.photosOnly = true;
                if (isVideo(state.current?.src)) {
                    state.current = isVideo(state.previous?.src) ? null : state.previous;
                }
                state.previous = null;
                state.pending = null;
                state.attempt++;
                state.loading = !state.current;
            } else if (current) {
                // Errors after the first frame can arrive during the next load.
                state.current = state.previous;
                state.previous = null;
                if (state.loading) {
                    state.attempt++;
                    state.pending = null;
                }
            } else {
                state.pending = null;
                state.loading = false;
            }
        },
        backgroundReady(state, { payload: attempt }) {
            if (state.pending?.renderId !== attempt) return;
            // Keep the old layer underneath the new one during the crossfade.
            state.previous = state.current;
            state.current = state.pending;
            state.pending = null;
            state.loading = false;
        },
        fadeFinished(state, { payload: attempt }) {
            if (state.current?.renderId === attempt) state.previous = null;
        }
    }
});

export const {
    controlsToggle,
    slideshowFocusChanged,
    nextBackground,
    backgroundSelected,
    backgroundFailed,
    videoFailed,
    backgroundReady,
    fadeFinished
} = slideshow.actions;

export default slideshow.reducer;
