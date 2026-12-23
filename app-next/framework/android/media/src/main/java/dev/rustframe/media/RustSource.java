package dev.rustframe.media;
import android.media.MediaDataSource;
import java.io.IOException;

/** Token lookup permits late Binder calls after teardown without a dangling pointer. */
final class RustSource extends MediaDataSource {
    private final long token;
    RustSource(long token) { this.token = token; }
    private static native int read(long token, long at, byte[] dst, int offset, int length);
    private static native long size(long token);
    @Override public long getSize() { return size(token); }
    @Override public int readAt(long at, byte[] dst, int offset, int length) throws IOException {
        if (length == 0) return 0;
        int result = read(token, at, dst, offset, length);
        if (result < 0) throw new IOException("Stream read failed");
        return result == 0 ? -1 : result;
    }
    @Override public void close() {}
}
