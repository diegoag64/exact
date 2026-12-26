package android.text;

import android.graphics.Canvas;
import android.graphics.Path;
import android.text.style.MetricAffectingSpan;
import android.text.style.ReplacementSpan;
import java.util.ArrayList;

/** Left-to-right lines of 20 px with characters of 10 px. They break after a space, or inside a word that is wider. */
public abstract class Layout {
    public enum Alignment { ALIGN_NORMAL, ALIGN_OPPOSITE, ALIGN_CENTER, ALIGN_LEFT, ALIGN_RIGHT }

    private final CharSequence source;
    private final String text;
    private final TextPaint paint;
    private final ArrayList<Integer> starts = new ArrayList<>();

    Layout(CharSequence source, TextPaint paint, int width) {
        this.source = source;
        text = source.toString();
        this.paint = paint;
        int fits = width / 10;
        for (int start = 0; start < text.length(); ) {
            starts.add(start);
            int space = text.lastIndexOf(' ', start + fits) + 1;
            start = text.length() - start <= fits ? text.length() : space > start ? space : start + Math.max(1, fits);
        }
        starts.add(text.length());
    }

    /** The runs of a first line, each with its background under its letters. */
    public void draw(Canvas canvas) {
        if (!(source instanceof Spanned spanned)) return;
        for (var span : spanned.getSpans(0, text.length(), MetricAffectingSpan.class)) {
            var run = new TextPaint(paint);
            span.updateDrawState(run);
            float left = spanned.getSpanStart(span) * 10, right = spanned.getSpanEnd(span) * 10;
            var ground = new TextPaint(0);
            ground.setColor(run.bgColor);
            if (run.bgColor != 0) canvas.drawRect(left, 0, right, 20, ground);
            canvas.drawText(text.substring(spanned.getSpanStart(span), spanned.getSpanEnd(span)), left, 16, run);
        }
    }

    public final CharSequence getText() { return source; }
    public final int getLineCount() { return starts.size() - 1; }
    public int getHeight() { return getLineCount() * 20; }
    public float getSpacingAdd() { return 0; }
    public int getLineBaseline(int line) { return line * 20 + 16; }
    /** The letters of a line, and the span's own size in place of the letters that it replaces. */
    public float getLineWidth(int line) {
        int start = getLineStart(line), end = getLineVisibleEnd(line);
        float width = (end - start) * 10;
        if (source instanceof Spanned spanned) {
            for (var span : spanned.getSpans(start, end, ReplacementSpan.class)) {
                int from = spanned.getSpanStart(span), to = spanned.getSpanEnd(span);
                width += span.getSize(paint, source, from, to, null) - (to - from) * 10;
            }
        }
        return width;
    }

    public final TextPaint getPaint() { return paint; }
    public int getLineStart(int line) { return starts.get(line); }
    public int getLineVisibleEnd(int line) { return getLineStart(line) + text.substring(getLineStart(line), getLineStart(line + 1)).stripTrailing().length(); }
    public int getLineForVertical(int y) { return Math.max(0, Math.min(starts.size() - 2, y / 20)); }
    public int getLineForOffset(int offset) {
        int line = 0;
        while (line < starts.size() - 2 && getLineStart(line + 1) <= offset) line++;
        return line;
    }
    public int getOffsetForHorizontal(int line, float x) {
        return getLineStart(line) + Math.max(0, Math.min(getLineVisibleEnd(line) - getLineStart(line), Math.round(x / 10)));
    }
    public float getPrimaryHorizontal(int offset) { return (offset - getLineStart(getLineForOffset(offset))) * 10; }
    public float getSecondaryHorizontal(int offset) { return getPrimaryHorizontal(offset); }
    public float getLineLeft(int line) { return 0; }
    public float getLineRight(int line) { return (getLineVisibleEnd(line) - getLineStart(line)) * 10; }
    public int getEllipsisCount(int line) { return 0; }
    public int getEllipsisStart(int line) { return 0; }
    public int getLineTop(int line) { return line * 20; }
    public int getLineBottom(int line) { return line * 20 + 20; }
    public int getParagraphDirection(int line) { return 1; }
    public boolean isRtlCharAt(int offset) { return false; }
    /** One box around all of the lines. */
    public void getSelectionPath(int start, int end, Path path) {
        int first = getLineForOffset(start), last = getLineForOffset(end - 1);
        float left = first == last ? getPrimaryHorizontal(start) : 0;
        path.reset();
        path.addRect(left, getLineTop(first), getPrimaryHorizontal(end - 1) + 10, getLineBottom(last), Path.Direction.CW);
    }
}
