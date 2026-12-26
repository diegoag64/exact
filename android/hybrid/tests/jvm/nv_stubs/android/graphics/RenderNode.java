package android.graphics;

/** Keeps the canvas that records its content. */
public final class RenderNode {
    public final RecordingCanvas recorded = new RecordingCanvas();

    public RenderNode(String label) {}
    public int top, bottom;
    public boolean setPosition(int left, int top, int right, int bottom) {
        this.top = top;
        this.bottom = bottom;
        return true;
    }
    public RecordingCanvas beginRecording() { return recorded; }
    public RecordingCanvas beginRecording(int width, int height) { return recorded; }
    public boolean hasDisplayList() { return true; }
    public void endRecording() {}
}
