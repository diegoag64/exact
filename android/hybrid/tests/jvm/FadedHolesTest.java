package exact.android;

import android.graphics.Canvas;
import android.graphics.RenderNode;
import java.util.ArrayList;
import java.util.List;
import kotlin.Unit;
import static exact.android.SceneKt.*;

/** The holes that a fading page or overlay leaves for the native views and videos under the canvas. */
final class FadedHolesTest {
    private final CanvasHandoffTest test;
    private final SceneState scene;
    private final SceneNode list;
    private final ExactCanvasView canvas;

    FadedHolesTest(CanvasHandoffTest test) {
        this.test = test;
        scene = test.scene;
        list = test.list;
        canvas = test.canvas;
    }

    void fadeOverlay(int kind, boolean ancestor) {
        var box = scene.getNodes().get(1);
        list.setKind(kind);
        list.setFlags(0);
        var fading = ancestor ? box : list;
        var timing = new CanvasTiming(0, 1, 0.2f, 0, 0, 0, 0);
        fading.setMotion$main(new CanvasMotion(0, 0, 0, 0, 0, 1, null, timing, null, 0, 0, 0, null, 0, 1, null));
        scene.getMotionIds$main().add(fading.getId());
        SceneMetadataKt.rebuildGestureAncestors(scene);
        if (kind == KIND_VIDEO) {
            canvas.setVideoAncestorCheck(id -> id == 1);
            canvas.setVideoVisibleCheck$main(id -> ExactVideoHost.Companion.projectVideoGeometry(
                    scene, list, 0, canvas::gestureTransform$main) != null);
            canvas.setVideoPreLayerPunch((c, node, w, h, d, vh, hidden, transform, punch) -> {
                VideoGeometryKt.punchMediaDescendants(c, scene, node, w, h, d, vh, hidden,
                        transform, canvas.getVideoAncestorCheck(), punch, 0);
                return Unit.INSTANCE;
            });
        } else {
            canvas.setNativeViewAncestorCheck$main(id -> id == 1 && fading.getOpacity() > 0);
            canvas.setNativeViewPunchClipOut$main((c, id, d, w, h) ->
                    fading.getOpacity() > 0 ? -1 : ExactCanvasView.PUNCH_SKIP_HIDDEN);
            canvas.setNativeViewPreLayerPunch$main((c, node, w, h, d, vh, hidden, transform, punch) ->
                    punch.invoke(c, list, list.getWidth(), list.getHeight()));
        }
        scene.setGesturesVersion(1);
        canvas.syncGesturesFromScene$main();
        var sample = canvas.gestureTransform$main(fading.getId());
        // Fade out, reverse midway, then fade in from zero with a delay.
        for (float[] frame : new float[][]{{0, 1}, {0, .5f}, {1, .5f}, {0, 0}, {1, 0}, {1, .5f}, {1, 1}}) {
            fading.setOpacity(frame[0]);
            sample.setOpacityOverride(frame[1]);
            var draw = new android.graphics.Canvas();
            canvas.draw(draw);
            boolean open = draw.ops.stream().takeWhile(op -> !op.op.equals("saveLayerAlpha")).anyMatch(op -> op.isClear);
            boolean closed = draw.ops.stream().noneMatch(op -> op.isClear);
            test.expect(frame[0] == 0 ? closed : open,
                    "overlay " + kind + " ancestor=" + ancestor + " target=" + frame[0] + " sample=" + frame[1] + draw.ops);
        }
    }

    /** A stacked video lies over its background and under a later box, fades with both, and needs no hole. */
    void stackedVideo() {
        var box = scene.getNodes().get(1);
        box.setOpacity(0.5f);
        box.setChildren(new int[]{3, 4});
        list.setKind(KIND_VIDEO);
        list.setFlags(0);
        list.setOpacity(0.5f);
        list.setBgColor(0xff00ffff);
        var above = new SceneNode(4);
        above.setParentId(1);
        above.setWidth(20);
        above.setHeight(20);
        above.setBgColor(0xffff0000);
        scene.getNodes().put(4, above);
        canvas.setVideoAncestorCheck(id -> id == 1);
        canvas.setVideoVisibleCheck$main(id -> true);
        canvas.setVideoPreLayerPunch((c, node, w, h, d, vh, hidden, transform, punch) -> punch.invoke(c, list, 400f, 700f));
        canvas.setStackedVideo$main((node, c, w, h) -> {
            var paint = new android.graphics.Paint();
            paint.setColor(0xff123456);
            if (c != null) c.drawRect(0f, 0f, w, h, paint);
            return node == list;
        });
        var draw = new android.graphics.Canvas();
        canvas.draw(draw);
        var seen = new ArrayList<String>();
        for (var op : draw.ops) {
            if (op.isClear) seen.add("hole");
            else if (op.op.startsWith("saveLayer")) seen.add("layer");
            else if (op.op.equals("drawRect")) seen.add(Integer.toHexString(op.color));
        }
        test.expect(seen.equals(List.of("layer", "layer", "ff00ffff", "ff123456", "ffff0000")), "a stacked video: " + draw.ops);
    }

    /** The holes in the page, then in each recording, for a view in a faded row of a list on a faded page. */
    private List<Long> holesOfFadedPage(boolean stretched, boolean still) {
        var view = new SceneNode(4);
        view.setKind(KIND_NATIVE_VIEW);
        view.setParentId(5);
        view.setWidth(100);
        view.setHeight(40);
        var row = new SceneNode(5);
        row.setParentId(3);
        row.setWidth(100);
        row.setHeight(40);
        row.setOpacity(0.5f);
        row.setChildren(new int[]{4});
        scene.getNodes().put(4, view);
        scene.getNodes().put(5, row);
        list.setChildren(new int[]{5});
        scene.getNodes().get(1).setOpacity(0.5f);
        canvas.setNativeViewAncestorCheck$main(id -> id == 1 || id == 3 || id == 5);
        canvas.setNativeViewPunchClipOut$main((target, id, density, w, h) -> -1);
        canvas.setNativeViewPreLayerPunch$main((target, node, w, h, density, height, lifted, transform, punch) -> {
            punch.invoke(target, view, 100f, 40f);
            return Unit.INSTANCE;
        });
        if (still) canvas.getEdges$main().setBehind(List.of(id -> id == 3));
        test.drag();
        test.context.edgeStretched = stretched;
        var frame = new ArrayList<Canvas>();
        frame.add(new Canvas() {
            @Override public boolean isHardwareAccelerated() { return true; }
            @Override public void drawRenderNode(RenderNode node) { frame.add(node.recorded); }
        });
        SdkLevel.at(31, () -> canvas.draw(frame.get(0)));
        return frame.stream().map(c -> c.ops.stream().filter(op -> op.isClear).count()).toList();
    }

    static void stretchedList() {
        // One hole before the page's layer opens, one before the row's, and one for the view.
        expectHoles(List.of(3L), new FadedHolesTest(new CanvasHandoffTest()).holesOfFadedPage(false, false), "at rest");
        expectHoles(List.of(0L, 1L), new FadedHolesTest(new CanvasHandoffTest()).holesOfFadedPage(true, false), "stretched");
        expectHoles(List.of(3L), new FadedHolesTest(new CanvasHandoffTest()).holesOfFadedPage(true, true), "a list that stays still");
    }

    private static void expectHoles(List<Long> expected, List<Long> actual, String when) {
        if (!expected.equals(actual)) throw new AssertionError(when + ": holes " + actual + ", expected " + expected);
    }
}
