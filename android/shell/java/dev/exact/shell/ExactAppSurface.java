package dev.exact.shell;

import android.app.Activity;
import android.graphics.Insets;
import android.graphics.PixelFormat;
import android.graphics.SurfaceTexture;
import android.view.Surface;
import android.view.TextureView;

/**
 * The view of a canvas that an app's own Rust type draws (LLP 1009). It passes the canvas's
 * arguments on, and gives the messages that the type sends.
 */
public final class ExactAppSurface extends ExactWorldSurface implements TextureView.SurfaceTextureListener {
    private SurfaceTexture source;
    private Surface window;

    @Override public void onSurfaceTextureAvailable(SurfaceTexture texture, int width, int height) {
        if (window != null) onSurfaceTextureDestroyed(source);
        window = new Surface(texture);
        source = texture;
        windowCreated(texture, window);
        onSurfaceTextureSizeChanged(texture, width, height);
    }

    @Override public void onSurfaceTextureSizeChanged(SurfaceTexture texture, int width, int height) {
        windowChanged(texture, PixelFormat.RGBA_8888, width, height);
    }

    @Override public boolean onSurfaceTextureDestroyed(SurfaceTexture texture) {
        if (window == null || texture != source) return true;
        windowDestroyed(texture);
        source = null;
        window.release();
        window = null;
        return true;
    }

    @Override public void onSurfaceTextureUpdated(SurfaceTexture texture) {}

    private static native void nativeSetArgs(long handle, byte[] args);
    private static native String nativeTakeMessage(long handle);

    public interface Glyphs {
        byte[] draw(String family, int weight, boolean italic, float size, String cluster);
    }

    private final Glyphs glyphs;
    private final Runnable heard;

    private byte[] onNativeGlyph(String family, int weight, boolean italic, float size, String cluster) {
        return glyphs.draw(family, weight, italic, size, cluster);
    }

    /** {@code heard} runs on the surface's frame thread, and says that a message waits. */
    public ExactAppSurface(Activity activity, String name, Listener listener, Runnable heard, Glyphs glyphs) {
        super(activity, listener);
        this.heard = heard;
        this.glyphs = glyphs;
        open(name);
        // The renderer waits for insets. The page has already applied them to the canvas.
        canvasInsets(Insets.NONE);
    }

    public void setArgs(byte[] args) {
        synchronized (handleLock) {
            if (handle != 0) nativeSetArgs(handle, args);
        }
    }

    /** The oldest message that waits, or null. */
    public String takeMessage() {
        synchronized (handleLock) {
            return handle == 0 ? null : nativeTakeMessage(handle);
        }
    }

    private void onNativeMessage() {
        heard.run();
    }
}
