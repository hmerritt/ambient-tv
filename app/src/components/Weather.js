import React, { useEffect, useRef, useState } from "react";
import { Animated, AppState, Image, StyleSheet, Text } from "react-native";

import env from "@/env";
import { getLocation } from "@/utils/location";
import { getWeather } from "@/utils/weather";

const Weather = ({ requestLocationPermission = true }) => {
    const [weather, setWeather] = useState(null);
    const opacity = useRef(new Animated.Value(0)).current;

    useEffect(() => {
        if (!env.OPENWEATHERMAP_KEY && !env.OPENWEATHERMAP_KEY_ALT) return;

        const controller = new AbortController();
        const { signal } = controller;
        let timer;
        let refreshing = false;
        let expiresAt = 0;
        const location = getLocation(requestLocationPermission).catch(() => null);

        const refresh = async () => {
            if (refreshing || signal.aborted) return;
            refreshing = true;
            clearTimeout(timer);
            try {
                const position = await location;
                if (!position || signal.aborted) return;
                const result = await getWeather(position, signal);
                if (signal.aborted) return;
                setWeather(result);
                expiresAt = result.expiresAt;
            } catch {
                // Keep the last reading during an outage and try again in five minutes.
                expiresAt = Date.now() + 5 * 60 * 1000;
            } finally {
                refreshing = false;
            }
            if (!signal.aborted) {
                timer = setTimeout(refresh, Math.max(0, expiresAt - Date.now()));
            }
        };

        refresh();
        const subscription = AppState.addEventListener("change", (state) => {
            if (state === "active" && Date.now() >= expiresAt) refresh();
        });
        return () => {
            controller.abort();
            clearTimeout(timer);
            subscription?.remove();
        };
    }, [requestLocationPermission]);

    // Once icon has loaded
    // -> animate opacity from 0 -> 1
    const onImageLoad = () => {
        Animated.timing(opacity, {
            toValue: 1,
            duration: env.ANIMATION_SHORT,
            useNativeDriver: true
        }).start();
    };

    return (
        <>
            {weather && (
                <Animated.View style={[styles.container, { opacity: opacity }]}>
                    <Text style={styles.text} textAnchor="middle">
                        {Math.round(weather.temp)}°
                    </Text>
                    <Image
                        source={weather.icon}
                        style={[styles.image]}
                        onLoad={onImageLoad}
                    />
                </Animated.View>
            )}
        </>
    );
};

const styles = StyleSheet.create({
    container: {
        flexDirection: "row",
        marginTop: 18
    },
    text: {
        opacity: 0.9,
        fontFamily: "Roboto-Medium",
        fontSize: 20,
        color: "#ffffff"
    },
    image: {
        width: 28,
        height: 28,
        marginLeft: 4
    }
});

export default Weather;
