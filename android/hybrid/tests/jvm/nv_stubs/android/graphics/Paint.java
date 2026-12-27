package android.graphics;

public class Paint {
    public static final int ANTI_ALIAS_FLAG = 1;

    public enum Cap { ROUND, SQUARE }
    public enum Join { ROUND }
    public void setStrokeCap(Cap cap) {}
    public void setStrokeJoin(Join join) {}
    public void setShadowLayer(float radius, float x, float y, int color) {}
    public void clearShadowLayer() {}
    public Shader setShader(Shader shader) { return null; }

    public enum Style { FILL, STROKE, FILL_AND_STROKE }

    private int color = 0xFF000000;
    private float strokeWidth = 0f;
    private float size;
    private Style style = Style.FILL;
    private Xfermode xfermode = null;

    public static class FontMetrics {
        public float ascent = -16, descent = 4, leading;
    }
    public FontMetrics getFontMetrics() { return new FontMetrics(); }
    public static class FontMetricsInt { public int ascent, descent; }
    public int getFontMetricsInt(FontMetricsInt out) {
        out.ascent = -16;
        out.descent = 4;
        return 20;
    }
    public float ascent() { return -16; }
    public float descent() { return 4; }
    /** Every letter is 10 pixels wide and a capital 8 tall. */
    public float measureText(String text) { return text.length() * 10f; }
    public void getTextBounds(String text, int start, int end, Rect out) { out.set(0, -8, 10 * (end - start), 0); }
    public float getTextSize() { return size; }
    public void setTextSize(float value) { size = value; }
    public Typeface setTypeface(Typeface face) { return face; }
    public float getLetterSpacing() { return 0; }
    public void setUnderlineText(boolean value) {}
    public void setStrikeThruText(boolean value) {}

    public void setAntiAlias(boolean value) {}
    public void setLetterSpacing(float value) {}
    public Typeface getTypeface() { return null; }
    public String getFontFeatureSettings() { return null; }
    public void setFontFeatureSettings(String value) {}
    public android.os.LocaleList getTextLocales() { return null; }
    public void setTextLocales(android.os.LocaleList value) {}
    public boolean isUnderlineText() { return false; }
    public boolean isStrikeThruText() { return false; }

    public Paint() {}
    public Paint(int flags) {}

    public int getColor() { return color; }
    public void setColor(int c) { color = c; }
    public float getStrokeWidth() { return strokeWidth; }
    public void setStrokeWidth(float w) { strokeWidth = w; }
    public Style getStyle() { return style; }
    public void setStyle(Style s) { style = s; }
    public Xfermode getXfermode() { return xfermode; }
    public ColorFilter getColorFilter() { return null; }
    public ColorFilter setColorFilter(ColorFilter filter) { return filter; }
    public Xfermode setXfermode(Xfermode x) {
        xfermode = x;
        return x;
    }
}
