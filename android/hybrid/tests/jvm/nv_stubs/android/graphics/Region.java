package android.graphics;

/** A region of one box, from a path of one box. */
public class Region {
    final Rect box = new Rect();

    public Region() {}
    public Region(int left, int top, int right, int bottom) { box.set(left, top, right, bottom); }

    public boolean setPath(Path path, Region clip) {
        var shape = path.lastRoundRect;
        box.set(Math.max(clip.box.left, Math.round(shape.left)), Math.max(clip.box.top, Math.round(shape.top)),
                Math.min(clip.box.right, Math.round(shape.right)), Math.min(clip.box.bottom, Math.round(shape.bottom)));
        return box.left < box.right && box.top < box.bottom;
    }
}
