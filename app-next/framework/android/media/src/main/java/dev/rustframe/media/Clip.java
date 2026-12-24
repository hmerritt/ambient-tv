package dev.rustframe.media;

import android.graphics.SurfaceTexture;
import android.media.*;
import android.os.*;
import android.view.Surface;
import java.io.*;
import java.nio.ByteBuffer;
import java.util.concurrent.atomic.AtomicBoolean;

/** Android's demuxer writes compressed samples directly into an NDK codec input buffer.
 * Only the graphics thread may call latch() or releaseTexture(). */
public final class Clip {
    private final SurfaceTexture texture;
    private final AtomicBoolean pending = new AtomicBoolean();
    private final MediaDataSource source;
    private MediaExtractor extractor;
    private MediaFormat format;
    public final Surface surface;
    public final float[] matrix = new float[16];
    public int width, height, rotation;
    public float frameRate;
    public long durationUs;
    public String mime;
    public long pts;
    private static native void ready(long token);

    public Clip(int id, long token) {
        source = new RustSource(token);
        // ID zero selects the native ImageReader destination created after open().
        if (id == 0) {
            texture = null;
            surface = null;
            return;
        }
        texture = new SurfaceTexture(id);
        surface = new Surface(texture);
        texture.setOnFrameAvailableListener(t -> {
            if (!pending.getAndSet(true)) ready(token);
        }, new Handler(Looper.getMainLooper()));
    }

    public boolean latch() {
        if (!pending.getAndSet(false)) return false;
        texture.updateTexImage();
        texture.getTransformMatrix(matrix);
        return true;
    }

    public void releaseTexture() {
        if (texture == null) return;
        texture.setOnFrameAvailableListener(null);
        surface.release();
        texture.release();
    }

    public void open() throws IOException {
        extractor = new MediaExtractor();
        extractor.setDataSource(source);
        for (int i = 0; i < extractor.getTrackCount(); i++) {
            format = extractor.getTrackFormat(i);
            mime = format.getString(MediaFormat.KEY_MIME);
            if (mime == null || !mime.startsWith("video/")) continue;
            extractor.selectTrack(i);
            width = format.getInteger(MediaFormat.KEY_WIDTH);
            height = format.getInteger(MediaFormat.KEY_HEIGHT);
            if (format.containsKey(MediaFormat.KEY_FRAME_RATE)) {
                try {
                    frameRate = format.getInteger(MediaFormat.KEY_FRAME_RATE);
                } catch (ClassCastException e) {
                    frameRate = format.getFloat(MediaFormat.KEY_FRAME_RATE);
                }
            }
            if (format.containsKey(MediaFormat.KEY_DURATION))
                durationUs = format.getLong(MediaFormat.KEY_DURATION);
            if (format.containsKey(MediaFormat.KEY_ROTATION))
                rotation = format.getInteger(MediaFormat.KEY_ROTATION);
            return;
        }
        throw new IOException("Missing video track");
    }

    public byte[] csd(int n) {
        ByteBuffer buf = format.getByteBuffer("csd-" + n);
        if (buf == null) return new byte[0];
        byte[] bytes = new byte[buf.remaining()];
        buf.get(bytes);
        return bytes;
    }

    public int read(ByteBuffer dst) {
        int size = extractor.readSampleData(dst, 0);
        if (size >= 0) {
            pts = extractor.getSampleTime();
            extractor.advance();
        }
        return size;
    }

    public void rewind() { extractor.seekTo(0, MediaExtractor.SEEK_TO_CLOSEST_SYNC); }

    public void closeReader() throws IOException {
        if (extractor != null) extractor.release();
        source.close();
    }
}

