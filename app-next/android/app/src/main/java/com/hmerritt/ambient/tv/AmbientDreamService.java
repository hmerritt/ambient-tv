package com.hmerritt.ambient.tv;

import android.service.dreams.DreamService;
import android.view.*;
import dev.rustframe.host.Host;

public final class AmbientDreamService extends DreamService implements SurfaceHolder.Callback {
    static { System.loadLibrary("ambient_tv"); }
    private final Host runtime = new AmbientHost(this);
    private long handle;
    private SurfaceView view;
    private boolean active;
    @Override public void onAttachedToWindow() {
        super.onAttachedToWindow();
        setInteractive(false);
        setFullscreen(true);
        runtime.setFont("Roboto-Medium.ttf");
        view = new SurfaceView(this);
        view.getHolder().addCallback(this);
        setContentView(view);
    }
    private void startSession() {
        if (active && handle == 0 && view != null && view.getHolder().getSurface().isValid())
            handle = runtime.attach(view.getHolder().getSurface());
    }
    private void stopSession() {
        long old = handle;
        handle = 0;
        if (old != 0) Host.detach(old);
    }
    @Override public void onDreamingStarted() { super.onDreamingStarted(); active = true; startSession(); }
    @Override public void onDreamingStopped() { active = false; stopSession(); super.onDreamingStopped(); }
    @Override public void surfaceCreated(SurfaceHolder holder) { startSession(); }
    @Override public void surfaceChanged(SurfaceHolder holder, int fmt, int w, int h) {
        if (handle != 0) Host.redraw(handle);
    }
    @Override public void surfaceDestroyed(SurfaceHolder holder) { stopSession(); }
    @Override public void onDetachedFromWindow() {
        active = false;
        stopSession();
        if (view != null) view.getHolder().removeCallback(this);
        view = null;
        super.onDetachedFromWindow();
    }
    @Override public void onDestroy() { active = false; stopSession(); super.onDestroy(); }
}
