package android.graphics;

public class RegionIterator {
    private Rect rest;
    public RegionIterator(Region region) { rest = region.box; }
    public boolean next(Rect out) {
        if (rest == null) return false;
        out.set(rest);
        rest = null;
        return true;
    }
}
