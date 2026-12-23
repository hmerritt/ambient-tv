import React, { useEffect, useRef } from "react";
import { Animated, StyleSheet, View } from "react-native";

import env from "@/env";

import BGAbout from "./BackgroundAsset/About/BGAbout";
import BGGradient from "./BackgroundAsset/BGGradient";
import Clock from "./Clock";
import Weather from "./Weather";

const Overlay = ({ focused, requestLocationPermission = true }) => {
    const opacity = useRef(new Animated.Value(0)).current;

    useEffect(() => {
        if (!focused) return;
        const animation = Animated.timing(opacity, {
            toValue: 1,
            duration: env.ANIMATION_LONG,
            useNativeDriver: true
        });
        animation.start();
        return () => animation.stop();
    }, [focused, opacity]);

    return (
        <Animated.View style={[styles.overlay, { opacity }]}>
            <BGGradient />
            <View style={styles.bottomRight}>
                <Weather
                    focused={focused}
                    requestLocationPermission={requestLocationPermission}
                />
                {focused && <Clock />}
            </View>
            <View style={styles.bottomLeft}>{focused && <BGAbout />}</View>
        </Animated.View>
    );
};

const styles = StyleSheet.create({
    overlay: {
        position: "absolute",
        left: 0,
        right: 0,
        width: "100%",
        height: "100%",
        flex: 1,
        zIndex: 50
    },
    bottomRight: {
        position: "absolute",
        bottom: 35,
        right: 55,
        flex: 1,
        flexDirection: "row",
        alignItems: "center",
        zIndex: 50
    },
    bottomLeft: {
        position: "absolute",
        bottom: 45,
        left: 55,
        zIndex: 49
    }
});

export default Overlay;
