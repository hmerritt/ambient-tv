import { createVideoPlayer } from "expo-video";
import { Platform } from "react-native";

// Each mounted layer owns its player. Allocate only after React commits the layer.
export function openBackgroundVideo(src, onFailure) {
    const android = Platform.OS === "android";
    let player;
    try {
        player = createVideoPlayer({ uri: src, useCaching: android });
        if (android) {
            // The disk cache does not limit ExoPlayer's in-memory sample queues.
            player.bufferOptions = {
                preferredForwardBufferDuration: 8,
                maxBufferBytes: 8 * 1024 * 1024,
                prioritizeTimeOverSizeThreshold: false,
                minBufferForPlayback: 1
            };
        }
        player.loop = true;
        player.muted = true;
    } catch (error) {
        player?.release();
        console.warn("Could not initialise background video", error);
        onFailure({ unavailable: true });
        return null;
    }

    let active = true;
    const handleStatus = ({ status, error }) => {
        if (!active) return;
        if (status === "error" || error) onFailure({ unavailable: false });
        else if (status === "readyToPlay") player.play();
    };
    const subscription = player.addListener("statusChange", handleStatus);
    // A cached video may already be ready when the listener attaches.
    handleStatus({ status: player.status });
    return {
        player,
        close() {
            active = false;
            subscription.remove();
            player.release();
        }
    };
}
