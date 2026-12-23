import { useFonts } from "expo-font";
import React, { useEffect, useState } from "react";
import { AppState, Platform, StyleSheet, View } from "react-native";
import { Provider, useSelector } from "react-redux";

import { createStore } from "@/state";
import { slideshowFocusChanged } from "@/state/reducers/bgImageReducer";

import BGSlideshow from "./BackgroundAsset/BGSlideshow";
import Controls from "./Controls";
import Overlay from "./Overlay";
import Title from "./Title";

const Scene = ({ interactive, requestLocationPermission }) => {
    const [laidOut, setLaidOut] = useState(false);
    const [fontsLoaded, fontError] = useFonts({
        "Roboto-Medium": require("../../assets/fonts/Roboto/Roboto-Medium.ttf")
    });
    const focused = useSelector((state) => state.bgImage.focused);
    const visible = useSelector((state) => !!state.bgImage.current);
    const fallback = useSelector(
        ({ bgImage }) => !bgImage.current && (!bgImage.loading || bgImage.attempt > 0)
    );

    // Give Android a real window to draw before mounting media and overlays.
    const ready = laidOut && (fontsLoaded || fontError);
    return (
        <View
            collapsable={false}
            style={[styles.root, fallback && styles.fallback]}
            onLayout={() => setLaidOut(true)}
        >
            {!fallback && focused && <Title />}
            {ready && <BGSlideshow />}
            {ready && (visible || fallback) && (
                <Overlay
                    focused={focused}
                    requestLocationPermission={requestLocationPermission}
                />
            )}
            {interactive && focused && visible && <Controls />}
        </View>
    );
};

const AmbientScene = ({ interactive = true, requestLocationPermission = true }) => {
    // The launcher and screensaver can share a JS runtime, but each owns its loads.
    const [store] = useState(createStore);

    useEffect(() => {
        if (!interactive || Platform.OS !== "android") return;
        const setFocus = (focused) => store.dispatch(slideshowFocusChanged(focused));
        // A permission dialog can consume the window blur before Home is pressed.
        // The dream also emits "active" on this host, so only window focus resumes us.
        const pause = AppState.addEventListener("change", (state) => {
            if (state !== "active") setFocus(false);
        });
        const blur = AppState.addEventListener("blur", () => setFocus(false));
        const focus = AppState.addEventListener("focus", () => setFocus(true));
        if (AppState.currentState === "background") setFocus(false);
        return () => {
            pause.remove();
            blur.remove();
            focus.remove();
        };
    }, [interactive, store]);

    return (
        <Provider store={store}>
            <Scene
                interactive={interactive}
                requestLocationPermission={requestLocationPermission}
            />
        </Provider>
    );
};

const styles = StyleSheet.create({
    root: {
        width: "100%",
        height: "100%",
        backgroundColor: "#ffffff"
    },
    fallback: { backgroundColor: "#10141b" }
});

export default AmbientScene;
