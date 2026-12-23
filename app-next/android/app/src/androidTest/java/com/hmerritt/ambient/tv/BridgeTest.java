package com.hmerritt.ambient.tv;

import android.content.*;
import android.content.pm.*;
import android.graphics.Bitmap;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import org.json.JSONObject;
import org.junit.Test;
import org.junit.runner.RunWith;
import static org.junit.Assert.*;

@RunWith(AndroidJUnit4.class)
public final class BridgeTest {
    private final Context app = InstrumentationRegistry.getInstrumentation().getTargetContext();

    @Test public void hostsAndResources() throws Exception {
        AmbientHost host = new AmbientHost(app);
        host.setFont("Roboto-Medium.ttf");
        assertTrue(host.density() > 0);
        assertTrue(host.clock().matches("[0-9]{2}:[0-9]{2}"));
        assertTrue(new JSONObject(host.config()).has("server"));
        Bitmap label = host.text("The quick brown fox", 38, 130);
        assertTrue(label.getWidth() <= 130);
        label.recycle();
        Bitmap icon = host.icon("icons/chevron-right.png");
        assertTrue(icon.getHeight() > 0);
        icon.recycle();
        assertEquals(android.app.NativeActivity.class, MainActivity.class.getSuperclass());
        System.loadLibrary("ambient_tv");
    }

    @Test public void dreamIsBoundByAndroid() throws Exception {
        ServiceInfo info = app.getPackageManager().getServiceInfo(
            new ComponentName(app, AmbientDreamService.class),0);
        assertTrue(info.exported);
        assertEquals("android.permission.BIND_DREAM_SERVICE",info.permission);
    }
}
