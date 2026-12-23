import * as Location from "expo-location";
import { Platform } from "react-native";

export const getLocation = async (requestPermission) => {
    // Dreams cannot open an Activity to request permission, so only inspect existing access.
    const { granted } = requestPermission
        ? await Location.requestForegroundPermissionsAsync()
        : await Location.getForegroundPermissionsAsync();

    if (!granted) return null;

    const location = await Location.getLastKnownPositionAsync({});
    if (location || !requestPermission || Platform.OS !== "web") return location;

    // A fresh browser tab has no last known position.
    return Location.getCurrentPositionAsync({ accuracy: Location.Accuracy.Lowest });
};
