package com.hmerritt.ambient.tv;

import android.Manifest;
import android.app.Activity;
import android.content.Context;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.location.*;
import android.net.ConnectivityManager;
import android.view.View;
import android.view.WindowManager;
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
    @Override public android.graphics.Bitmap photo(String path, int width, int height) throws IOException {
        // On launch the decoder can run before there is a native window to measure.
        if (width == 0 || height == 0) {
            android.util.DisplayMetrics size = context.getResources().getDisplayMetrics();
            width = size.widthPixels;
            height = size.heightPixels;
        }
        return super.photo(path, width, height);
    }
    private String option(String name) {
        if ("benchmark".equals(BuildConfig.BUILD_TYPE) && context instanceof Activity) {
            return ((Activity)context).getIntent().getStringExtra(name);
        }
        return null;
    }

    @Override public String renderer() {
        return "vulkan".equals(option("renderer")) ? "vulkan" : "gles";
    }

    @Override public String config() {
        String workload = option("workload");
        if (workload != null && workload.matches("photo|video|fade|skip|freeze|dual")) {
            return "{\"server\":\"http://127.0.0.1:8766/" + workload
                + "\",\"title\":\"Ambient TV\",\"interval\":" + ("fade".equals(workload) || "dual".equals(workload) || "freeze".equals(workload) ? 5 : 120)
                + ",\"fixed_order\":true,\"decoders\":"
                + ("freeze".equals(workload) ? 1 : 2) + "}";
        }
        try (InputStream stream = context.getAssets().open("config.json");
             Scanner scanner = new Scanner(stream, "UTF-8")) {
            return scanner.useDelimiter("\\A").next();
        } catch (Exception e) { return "{}"; }
    }
    public String clock() {
        Calendar now = Calendar.getInstance();
        return String.format(Locale.ROOT, "%02d:%02d", now.get(Calendar.HOUR_OF_DAY), now.get(Calendar.MINUTE));
    }
    public String prefetchPolicy() {
        ConnectivityManager network = context.getSystemService(ConnectivityManager.class);
        return network != null && !network.isActiveNetworkMetered() ? "allow" : "defer";
    }

    // Called on a render thread only when the scene, weather or minute changes.
    public void sceneChanged(String description, boolean hasMedia, boolean interactiveVideo) {
        if (!(context instanceof Activity)) return;
        Activity activity = (Activity) context;
        activity.runOnUiThread(() -> {
            if (activity.isDestroyed()) return;
            boolean tv = (activity.getResources().getConfiguration().uiMode
                & Configuration.UI_MODE_TYPE_MASK) == Configuration.UI_MODE_TYPE_TELEVISION;
            int flag = WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON;
            if (hasMedia && (!tv || interactiveVideo)) activity.getWindow().addFlags(flag);
            else activity.getWindow().clearFlags(flag);

            View content = activity.findViewById(android.R.id.content);
            if (content != null) {
                content.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_YES);
                content.setContentDescription(hasMedia
                    ? activity.getString(R.string.scene_controls, description) : description);
            }
        });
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

