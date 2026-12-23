import { createSlice } from "@reduxjs/toolkit";

const slideshow = createSlice({
    name: "bgImage",
    initialState: {
        showControls: false,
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
        nextBackground(state) {
            state.attempt++;
            state.loading = true;
            state.pending = null;
        },
        backgroundSelected(state, { payload: { attempt, background } }) {
            if (attempt !== state.attempt || !state.loading) return;
            if (background.src === state.current?.src) {
                // A single-item feed can stay on screen without another fade.
                state.loading = false;
                return;
            }
            state.pending = { ...background, renderId: attempt };
        },
        backgroundFailed(state, { payload: attempt }) {
            if (attempt !== state.attempt || !state.loading) return;
            state.pending = null;
            state.loading = false;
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
    nextBackground,
    backgroundSelected,
    backgroundFailed,
    backgroundReady,
    fadeFinished
} = slideshow.actions;

export default slideshow.reducer;
