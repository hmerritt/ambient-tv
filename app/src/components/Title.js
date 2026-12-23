import React, { useEffect, useRef } from "react";
import { Animated, StyleSheet, Text } from "react-native";
import { useSelector } from "react-redux";

import env from "@/env";

const Title = () => {
    const loading = useSelector((state) => !state.bgImage.current);
    const opacity = useRef(new Animated.Value(loading ? 1 : 0)).current;

    useEffect(() => {
        if (loading) {
            opacity.setValue(1);
            return;
        }
        const animation = Animated.timing(opacity, {
            toValue: 0,
            duration: env.ANIMATION_LONG / 2,
            useNativeDriver: true
        });
        animation.start();
        return () => animation.stop();
    }, [loading, opacity]);

    return (
        <Animated.View style={[styles.overlay, { opacity }]}>
            <Text style={styles.text}>{env.TITLE}</Text>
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
        alignItems: "center",
        justifyContent: "center",
        zIndex: 1
    },
    text: {
        fontFamily: "Roboto-Medium",
        fontSize: 15,
        color: "#444444"
    }
});

export default Title;
