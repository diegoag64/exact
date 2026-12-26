package android.text;

import android.graphics.Paint;

public class TextPaint extends Paint {
    public float density = 1;
    public int bgColor;

    public TextPaint(int flags) { super(flags); }
    public TextPaint(Paint paint) {
        setTextSize(paint.getTextSize());
        setColor(paint.getColor());
    }
}
