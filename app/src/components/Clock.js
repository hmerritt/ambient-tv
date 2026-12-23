import moment from "moment";
import React, { useEffect, useState } from "react";
import { AppState, StyleSheet, Text } from "react-native";

const Clock = () => {
    // Leave the static web export free of the build machine's time.
    const [clock, setClock] = useState("");

    useEffect(() => {
        let timer;
        const sync = () => {
            clearTimeout(timer);
            const now = Date.now();
            setClock(moment(now).format("HH:mm"));
            timer = setTimeout(sync, 60000 - (now % 60000));
        };

        sync();
        const subscription = AppState.addEventListener("change", (state) => {
            if (state === "active") sync();
        });
        return () => {
            clearTimeout(timer);
            subscription?.remove();
        };
    }, []);

    return <Text style={styles.text}>{clock}</Text>;
};

const styles = StyleSheet.create({
    text: {
        opacity: 0.9,
        fontFamily: "Roboto-Medium",
        fontSize: 45,
        color: "#ffffff",
        paddingLeft: 25
    }
});

export default Clock;
