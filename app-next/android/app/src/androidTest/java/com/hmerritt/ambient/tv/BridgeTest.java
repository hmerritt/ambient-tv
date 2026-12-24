package com.hmerritt.ambient.tv;

import android.content.*;
import android.content.pm.*;
import android.content.res.Configuration;
import android.graphics.Bitmap;
import android.net.ConnectivityManager;
import android.net.Uri;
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
        JSONObject config = new JSONObject(host.config());
        assertTrue(config.has("server") || config.has("rss"));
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

    @Test public void deepLinkStillResolvesToLauncher() {
        Intent link = new Intent(Intent.ACTION_VIEW, Uri.parse("ambient-tv://open"))
            .addCategory(Intent.CATEGORY_BROWSABLE).setPackage(app.getPackageName());
        assertEquals(MainActivity.class.getName(), link.resolveActivity(app.getPackageManager()).getClassName());
    }

    @Test public void prefetchRespectsNetworkCostAndMissingService() {
        ConnectivityManager network = app.getSystemService(ConnectivityManager.class);
        String policy = network != null && !network.isActiveNetworkMetered() ? "allow" : "defer";
        assertEquals(policy, new AmbientHost(app).prefetchPolicy());
        Context offline = new ContextWrapper(app) {
            @Override public Object getSystemService(String name) {
                return CONNECTIVITY_SERVICE.equals(name) ? null : super.getSystemService(name);
            }
        };
        assertEquals("defer", new AmbientHost(offline).prefetchPolicy());
    }

    @Test public void televisionIconMeetsMinimumSize() {
        Configuration config = new Configuration(app.getResources().getConfiguration());
        config.uiMode = Configuration.UI_MODE_TYPE_TELEVISION;
        config.densityDpi = 320;
        Context tv = app.createConfigurationContext(config);
        for (int icon : new int[]{R.mipmap.ic_launcher, R.mipmap.ic_launcher_round}) {
            android.graphics.drawable.Drawable image = tv.getDrawable(icon);
            assertTrue(image.getIntrinsicWidth() >= 160);
            assertTrue(image.getIntrinsicHeight() >= 160);
        }
    }
}
