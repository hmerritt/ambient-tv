import { VideoView, setVideoCacheSizeAsync, useVideoPlayer } from "expo-video";
import React, { useCallback, useEffect, useRef } from "react";
import { Animated, Image, Platform, StyleSheet } from "react-native";
import { useDispatch } from "react-redux";

import env from "@/env";
import {
    backgroundFailed,
    backgroundReady,
    fadeFinished
} from "@/state/reducers/bgImageReducer";
import { isVideo } from "@/utils/assets";

// Android buffers multiple loops of short clips. Share a small cache across both scenes.
const useCaching = Platform.OS === "android";
if (useCaching) {
    setVideoCacheSizeAsync(128 * 1024 * 1024).catch((error) =>
        console.warn("Could not set video cache size", error)
    );
}

const BackgroundVideo = ({ src, onReady, onError }) => {
    const player = useVideoPlayer({ uri: src, useCaching }, (videoPlayer) => {
        videoPlayer.loop = true;
        videoPlayer.muted = true;
    });

    useEffect(() => {
        const handleStatus = ({ status, error }) => {
            if (status === "error" || error) onError();
            else if (status === "readyToPlay") player.play();
        };
        const subscription = player.addListener("statusChange", handleStatus);
        // A cached video may already be ready when the listener attaches.
        handleStatus({ status: player.status });
        return () => subscription.remove();
    }, [player, onError]);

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

const BackgroundAsset = ({ background, current }) => {
    const { src, renderId } = background;
    const dispatch = useDispatch();
    const opacity = useRef(new Animated.Value(0)).current;

    const onReady = () => dispatch(backgroundReady(renderId));
    const onError = useCallback(() => {
        dispatch(backgroundFailed(renderId));
    }, [dispatch, renderId]);

    useEffect(() => {
        if (!current) return;
        const animation = Animated.timing(opacity, {
            toValue: 1,
            duration: env.ANIMATION_LONG,
            useNativeDriver: true
        });
        animation.start(({ finished }) => {
            if (finished) dispatch(fadeFinished(renderId));
        });
        return () => animation.stop();
    }, [current, dispatch, opacity, renderId]);

    return (
        <Animated.View style={[StyleSheet.absoluteFill, { opacity }]}>
            {isVideo(src) ? (
                <BackgroundVideo src={src} onReady={onReady} onError={onError} />
            ) : (
                <Image
                    source={{ uri: src }}
                    resizeMode="cover"
                    style={styles.image}
                    onLoad={onReady}
                    onError={onError}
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
