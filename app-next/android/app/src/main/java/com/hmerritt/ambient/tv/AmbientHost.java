package com.hmerritt.ambient.tv;

import android.Manifest;
import android.app.Activity;
import android.content.Context;
import android.content.pm.PackageManager;
import android.location.*;
import dev.rustframe.host.Host;
import dev.rustframe.media.*;
import java.io.*;
import java.util.*;
import org.json.*;

public final class AmbientHost extends Host {
    public AmbientHost(Context context) { super(context); }

    public Clip createVideo(int id, long token) {
        return new Clip(id, token);
    }
    @Override public String config() {
        try (InputStream stream = context.getAssets().open("config.json");
             Scanner scanner = new Scanner(stream, "UTF-8")) {
            return scanner.useDelimiter("\\A").next();
        } catch (Exception e) { return "{}"; }
    }
    public String clock() {
        Calendar now = Calendar.getInstance();
        return String.format(Locale.ROOT, "%02d:%02d", now.get(Calendar.HOUR_OF_DAY), now.get(Calendar.MINUTE));
    }
    private boolean hasPermission() {
        return context.checkSelfPermission(Manifest.permission.ACCESS_COARSE_LOCATION)
            == PackageManager.PERMISSION_GRANTED;
    }
    public void requestWeatherAccess(Activity activity) {
        if (hasPermission()) return;
        try {
            JSONArray keys = new JSONObject(config()).optJSONArray("weather");
            if (keys == null) return;
            for (int i = 0; i < keys.length(); i++) {
                if (!keys.optString(i).isEmpty()) {
                    activity.requestPermissions(new String[]{Manifest.permission.ACCESS_COARSE_LOCATION,
                        Manifest.permission.ACCESS_FINE_LOCATION}, 12);
                    break;
                }
            }
        } catch (JSONException ignored) {}
    }
    public String location() {
        if (!hasPermission()) return "";
        LocationManager manager = context.getSystemService(LocationManager.class);
        if (manager == null) return "";
        Location best = null;
        for (String provider : manager.getProviders(true)) {
            try {
                Location l = manager.getLastKnownLocation(provider);
                if (l != null && (best == null || l.getTime() > best.getTime())) best = l;
            } catch (SecurityException | IllegalArgumentException ignored) {}
        }
        return best == null ? "" : best.getLatitude() + "," + best.getLongitude();
    }
}

