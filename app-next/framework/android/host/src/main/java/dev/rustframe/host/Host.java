package dev.rustframe.host;

import android.content.Context;
import android.graphics.*;
import android.text.TextPaint;
import android.text.TextUtils;
import android.util.DisplayMetrics;
import android.view.Surface;
import java.io.*;
import java.util.Locale;

/** Per-consumer bridge. Native code owns the event loop, window and GPU objects. */
public class Host {
    protected final Context context;
    private Typeface font;
    public Host(Context ctx) { context = ctx; }
    public void setFont(String name) { font = Typeface.createFromAsset(context.getAssets(), name); }
    public float density() { return context.getResources().getDisplayMetrics().density; }
    public float textScale() {
        return android.util.TypedValue.applyDimension(android.util.TypedValue.COMPLEX_UNIT_SP,
            1, context.getResources().getDisplayMetrics());
    }
    /** Override to request Vulkan in a build with the vulkan feature. */
    public String renderer() { return "gles"; }
    public String config() { return "{}"; }
    public String dataDir() { return context.getNoBackupFilesDir().getAbsolutePath(); }
    public String cacheDir() { return context.getCacheDir().getAbsolutePath(); }

    // A new bitmap is only needed after the text, typography or viewport changes.
    public Bitmap text(String value, float size, int maxWidth) {
        TextPaint p = new TextPaint(Paint.ANTI_ALIAS_FLAG);
        p.setColor(Color.WHITE);
        p.setTypeface(font);
        p.setTextSize(size);
        if (maxWidth > 0) value = TextUtils.ellipsize(value, p, maxWidth, TextUtils.TruncateAt.END).toString();
        Paint.FontMetricsInt metrics = p.getFontMetricsInt();
        int width = Math.max(1, (int)Math.ceil(p.measureText(value)));
        Bitmap b = Bitmap.createBitmap(width, metrics.bottom - metrics.top, Bitmap.Config.ARGB_8888);
        new Canvas(b).drawText(value, 0, -metrics.top, p);
        return b;
    }
    public Bitmap icon(String asset) throws IOException {
        try (InputStream stream = context.getAssets().open(asset)) {
            return BitmapFactory.decodeStream(stream);
        }
    }
    public Bitmap photo(String path, int width, int height) throws IOException {
        BitmapFactory.Options o = new BitmapFactory.Options();
        o.inJustDecodeBounds = true;
        BitmapFactory.decodeFile(path, o);
        if(o.outWidth <= 0 || o.outHeight <= 0) throw new IOException("Invalid bitmap");
        int rotation = 0;
        try {
            int exif = new android.media.ExifInterface(path).getAttributeInt("Orientation", 1);
            if(exif == 6) rotation = 90;
            if(exif == 3) rotation = 180;
            if(exif == 8) rotation = 270;
        } catch(IOException ignored) {}
        if(rotation % 180 != 0) { int tmp = width; width = height; height = tmp; }
        o.inSampleSize = 1;
        while ((o.outWidth/o.inSampleSize >= width*2 && o.outHeight/o.inSampleSize >= height*2)
                || Math.max(o.outWidth,o.outHeight)/o.inSampleSize > 4096
                || (long)(o.outWidth/o.inSampleSize)*(o.outHeight/o.inSampleSize) > 10000000)
            o.inSampleSize *= 2;
        o.inJustDecodeBounds = false;
        o.inPreferredConfig = Bitmap.Config.ARGB_8888;
        Bitmap b = BitmapFactory.decodeFile(path, o);
        if (b == null) throw new IOException("Decode failed");
        if (rotation == 0) return b;
        Matrix m = new Matrix();
        m.postRotate(rotation);
        Bitmap result = Bitmap.createBitmap(b, 0, 0, b.getWidth(), b.getHeight(), m, true);
        if (result != b) b.recycle();
        return result;
    }

    /** For a Service or another surface owner. Call these methods on the main thread. */
    public native long attach(Surface surface);
    public static native void detach(long session);
    public static native void redraw(long session);
}

