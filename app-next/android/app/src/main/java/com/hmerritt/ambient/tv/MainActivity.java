package com.hmerritt.ambient.tv;

import android.app.NativeActivity;
import android.os.Bundle;
import android.view.*;
import dev.rustframe.host.Host;

public final class MainActivity extends NativeActivity {
    static { System.loadLibrary("ambient_tv"); }
    public final Host runtime = new AmbientHost(this);
    @Override protected void onCreate(Bundle state) {
        runtime.setFont("Roboto-Medium.ttf");
        super.onCreate(state);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        ((AmbientHost)runtime).requestWeatherAccess(this);
    }
    @Override public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        if (focused) getWindow().getDecorView().setSystemUiVisibility(
            View.SYSTEM_UI_FLAG_HIDE_NAVIGATION | View.SYSTEM_UI_FLAG_FULLSCREEN |
            View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN |
            View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION | View.SYSTEM_UI_FLAG_LAYOUT_STABLE);
    }
}
