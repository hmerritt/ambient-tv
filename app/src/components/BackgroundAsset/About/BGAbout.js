import React, { useEffect, useRef } from "react";
import { Animated } from "react-native";
import { useSelector } from "react-redux";

import env from "@/env";

import Attribution from "./Attribution";
import Description from "./Description";

const BGAbout = () => {
    const background = useSelector((state) => state.bgImage.current);
    const fade = useRef(new Animated.Value(0)).current;

    useEffect(() => {
        if (!background) return;
        fade.setValue(0);
        const animation = Animated.timing(fade, {
            toValue: 1,
            duration: env.ANIMATION_LONG,
            delay: env.ANIMATION_LONG / 2.2,
            useNativeDriver: true
        });
        animation.start();
        return () => animation.stop();
    }, [background, fade]);

    if (!background) return null;

    return (
        <Animated.View style={{ opacity: fade }}>
            <Description background={background} />
            <Attribution background={background} />
        </Animated.View>
    );
};

export default BGAbout;
