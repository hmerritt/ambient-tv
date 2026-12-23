import axios from "axios";
import moment from "moment";

import env from "@/env";

import * as storage from "./storage";
import assets from "./assets";

const validWeather = (data) =>
    Number.isFinite(data?.main?.temp) && data?.weather?.[0]?.icon;

export const getWeather = async ({ coords }, signal) => {
    let cache = await storage.get("weather");
    if (
        !validWeather(cache?.data) ||
        !Number.isFinite(cache.expire) ||
        cache.expire <= moment().unix()
    ) {
        const primary = env.OPENWEATHERMAP_KEY || env.OPENWEATHERMAP_KEY_ALT;
        const apiKey =
            moment().minute() % 2 ? primary : env.OPENWEATHERMAP_KEY_ALT || primary;
        const { data } = await axios.get(
            "https://api.openweathermap.org/data/2.5/weather",
            {
                params: {
                    lat: coords.latitude,
                    lon: coords.longitude,
                    units: "metric",
                    appid: apiKey
                },
                signal,
                timeout: 15000
            }
        );
        if (!validWeather(data)) throw new Error("Invalid weather data");
        cache = { data, expire: moment().add(4, "h").unix() };
        await storage.set("weather", cache);
    }

    return {
        temp: cache.data.main.temp,
        icon: mapOpenweathermapIcon(cache.data.weather[0].icon),
        expiresAt: cache.expire * 1000
    };
};

/**
 * Map openweathermap icon to actual icon filename
 *
 * @param {String} openweathermap icon text
 * @return {String} icon filename
 */
export const mapOpenweathermapIcon = (iconCode) => {
    switch (iconCode) {
        case "01d": // clear sky
        case "01n":
            return assets.icons.sunny;

        case "02d": // few clouds
        case "02n":
            return assets.icons.sunny_s_cloudy;

        case "04d": // broken clouds
        case "04n":
            return assets.icons.partly_cloudy;

        case "03d": // scattered clouds
        case "03n":
            return assets.icons.cloudy;

        case "09d": // shower rain
        case "09n":
            return assets.icons.rain_heavy;

        case "10d": // rain
        case "10n":
            return assets.icons.rain;

        case "11d": // thunderstorm
        case "11n":
            return assets.icons.thunderstorms;

        case "13d": // snow
        case "13n":
            return assets.icons.snow;

        case "50d": // mist
        case "50n":
            return assets.icons.mist;

        default:
            return assets.icons.sunny_s_cloudy;
    }
};
