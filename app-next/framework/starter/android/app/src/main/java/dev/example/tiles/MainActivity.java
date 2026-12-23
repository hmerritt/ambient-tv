package dev.example.tiles;
import dev.rustframe.host.Host;
public final class MainActivity extends android.app.NativeActivity {
    static { System.loadLibrary("tile_example"); }
    public final Host runtime = new Host(this) {
        @Override public String renderer() {
            return "vulkan".equals(getIntent().getStringExtra("renderer")) ? "vulkan" : "gles";
        }
    };
}
