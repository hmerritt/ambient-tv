import { VideoView, setVideoCacheSizeAsync } from "expo-video";
import React, { useEffect, useRef, useState } from "react";
import { Animated, Image, Platform, StyleSheet } from "react-native";
import { useDispatch } from "react-redux";

import env from "@/env";
import {
    backgroundFailed,
    backgroundReady,
    fadeFinished,
    videoFailed
} from "@/state/reducers/bgImageReducer";
import { isVideo } from "@/utils/assets";

import { openBackgroundVideo } from "./videoPlayback";

if (Platform.OS === "android") {
    setVideoCacheSizeAsync(128 * 1024 * 1024).catch((error) =>
        console.warn("Could not set video cache size", error)
    );
}

const BackgroundVideo = ({ src, renderId, onReady }) => {
    const dispatch = useDispatch();
    const [player, setPlayer] = useState(null);

    useEffect(() => {
        const video = openBackgroundVideo(src, ({ unavailable }) =>
            dispatch(videoFailed({ renderId, unavailable }))
        );
        if (!video) return;
        setPlayer(video.player);
        return video.close;
    }, [dispatch, renderId, src]);

    if (!player) return null;
    return (
        <VideoView
            player={player}
            contentFit="cover"
            style={styles.image}
            surfaceType="textureView"
            nativeControls={false}
            fullscreenOptions={{ enable: false }}
            allowsPictureInPicture={false}
            allowsVideoFrameAnalysis={false}
            onFirstFrameRender={onReady}
        />
    );
};

const BackgroundAsset = ({ background, current, focused, finishingFade }) => {
    const { src, renderId } = background;
    const dispatch = useDispatch();
    const opacity = useRef(new Animated.Value(0)).current;
    const faded = useRef(false);

    const onReady = () => dispatch(backgroundReady(renderId));

    useEffect(() => {
        if (!current || faded.current) return;
        if (!focused) {
            opacity.setValue(1);
            faded.current = true;
            return;
        }
        const animation = Animated.timing(opacity, {
            toValue: 1,
            duration: finishingFade ? 150 : env.ANIMATION_LONG,
            useNativeDriver: true
        });
        animation.start(({ finished }) => {
            if (!finished) return;
            faded.current = true;
            dispatch(fadeFinished(renderId));
        });
        return () => animation.stop();
    }, [current, dispatch, finishingFade, focused, opacity, renderId]);

    return (
        <Animated.View collapsable={false} style={[StyleSheet.absoluteFill, { opacity }]}>
            {isVideo(src) ? (
                <BackgroundVideo src={src} renderId={renderId} onReady={onReady} />
            ) : (
                <Image
                    source={{ uri: src }}
                    resizeMode="cover"
                    resizeMethod="resize"
                    fadeDuration={0}
                    style={styles.image}
                    onLoad={onReady}
                    onError={() => dispatch(backgroundFailed(renderId))}
                />
            )}
        </Animated.View>
    );
};

const styles = StyleSheet.create({
    image: {
        width: "100%",
        height: "100%"
    }
});

export default BackgroundAsset;
