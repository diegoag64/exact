package exact.android

import android.util.Log
import android.widget.FrameLayout
import dev.exact.shell.ExactAppSurface
import dev.exact.shell.ExactWorldSurface

/** The host of an app's own surfaces, between a stand-in view and a stand-in page. */
class SurfaceHostTest {
    private val activity = ExactActivity()
    private val root = FrameLayout()
    private val page = ExactCanvasView()
    private val host = ExactWorldHost()
    private val queue = ExactWorldPostQueue()

    init {
        ExactAppSurface.opened.clear()
        Log.lines.clear()
        SurfaceNative.heard.clear()
        SurfaceNative.shown = emptyList()
        SurfaceNative.scene = emptyList()
        host.attach(activity, root, page, { _, _ -> })
        host.onStart()
        host.onResume()
        host.onWindowFocusChanged(true)
    }

    private fun row(node: Int, name: String, args: String, generation: Int = 1) =
        ShownSurface(node, generation, name, args.toByteArray())

    /** A turn after which the page shows `rows`, and the host has its scene. */
    private fun shows(vararg rows: ShownSurface) {
        SurfaceNative.shown = rows.toList()
        turn()
        SurfaceNative.scene = rows.toList()
        turn()
    }

    private fun turn() {
        activity.onOwner.addLast { queue.drainOnOwner(1L, host) {} }
        activity.settle()
    }

    private fun mounted() = ExactAppSurface.opened.last()

    private fun heard() = SurfaceNative.heard.toList().also { SurfaceNative.heard.clear() }

    fun theSurfaceTracksTheCanvasAndItsClip() {
        shows(row(4, "meter", ""))
        check(page.invalidations > 0)
        page.scene.dirty = 0
        val child = android.view.View(page.context)
        page.surfaces.singleOrNull()!!.onDescendantInvalidated(child, child)
        expect(4, page.scene.dirty)
        check(page.hasSurface(SceneNode(4, 1)))
        check(!page.hasSurface(SceneNode(4, 2)))
        fun draw(width: Float, outside: Boolean = false, corner: Boolean = false): List<Int> {
            val canvas = android.graphics.Canvas()
            canvas.empty = outside
            page.drawSurface(SceneNode(4, 1), canvas, width, 80f, if (corner) android.graphics.Path() else null)
            expect(outside, canvas.empty)
            if (canvas.pixels.isNotEmpty()) {
                expect(width, canvas.pixels[0] * canvas.scaleX)
                expect(80f, canvas.pixels[1] * canvas.scaleY)
            }
            return canvas.pixels
        }
        expect(emptyList<Int>(), draw(120f))
        mounted().listener.onReady()
        expect(listOf(120, 80), draw(120f))
        expect(emptyList<Int>(), draw(120f, corner = true))
        expect(emptyList<Int>(), draw(0f))
        val texture = page.surfaces.singleOrNull()!!.texture
        val before = texture.frames
        val hidden = android.graphics.Canvas()
        page.draw(hidden)
        expect(before + 1, texture.frames)
        expect(emptyList<Int>(), hidden.pixels)
        check(!hidden.empty)
        expect(emptyList<Int>(), draw(120f, outside = true))
        expect(listOf(1, 80), draw(0.1f))
        expect(listOf(90, 80), draw(90f))
        expect(1, ExactAppSurface.opened.size)
        expect(emptyList<Int>(), draw(4097f))
        expect(emptyList<Int>(), draw(4097f))
        expect(1, root.children.size)
        check(page.surfaces.singleOrNull() != null)
        activity.settle()
        expect(0, root.children.size)
        expect("destroy", mounted().calls.last())
        check(heard().single().startsWith("4 error Surface is 4097x80"))
        expect(null, page.surfaces.singleOrNull())
        shows(row(4, "meter", "changed"))
        expect(emptyList<Int>(), draw(120f))
        expect(1, ExactAppSurface.opened.size)
        shows(row(4, "meter", "", generation = 2))
        expect(2, ExactAppSurface.opened.size)
        shows()
    }

    fun aCachedParentNeverReplaysTheTexture() {
        shows(row(4, "meter", ""))
        val texture = page.surfaces.singleOrNull()!!.texture
        mounted().listener.onReady()
        val cached = mutableSetOf<Int>()
        var replays = 0
        page.paint = { canvas ->
            val parent = page.scene.parent
            if (page.hasSurfaceDescendant(parent) || cached.add(parent)) {
                page.drawSurface(SceneNode(4, 1), canvas, 32f, 24f, null)
            } else {
                replays++
            }
        }
        for (parent in listOf(2, 2, 3, 3)) {
            page.scene.parent = parent
            val before = texture.frames + replays
            page.draw(android.graphics.Canvas())
            expect(before + 1, texture.frames + replays)
            check(!page.hasSurfaceDescendant(if (parent == 2) 3 else 2))
        }
    }

    fun aSurfaceGetsItsArgumentsBeforeWhatThePageSends() {
        Native.posts.addLast(arrayOf("meter", "first"))
        Native.posts.addLast(arrayOf("meter", "second"))
        shows(row(4, "meter", "a=1"))
        val started = listOf("args a=1", "start", "resume", "focus true")
        expect(started + listOf("post first", "post second"), mounted().calls)
        expect(1, root.children.size)

        mounted().calls.clear()
        Native.posts.addLast(arrayOf("meter", "third"))
        shows(row(4, "meter", "a=2"))
        turn()
        expect(listOf("args a=2", "post third"), mounted().calls)
        expect(1, ExactAppSurface.opened.size)
    }

    fun thePageHearsEachTextOnceItHasTheCanvas() {
        SurfaceNative.shown = listOf(row(4, "meter", ""))
        turn()
        mounted().sends("one")
        activity.settle()
        SurfaceNative.scene = SurfaceNative.shown
        turn()
        expect(listOf("4 message one"), heard())
        SurfaceNative.scene = emptyList()
        mounted().sends("two")
        mounted().sends("pending")
        mounted().listener.onFailure("lost")
        activity.settle()
        expect(emptyList<String>(), heard())
        SurfaceNative.scene = SurfaceNative.shown
        turn()
        expect(listOf("4 message two", "4 message pending", "4 error lost"), heard())
        expect(2, activity.drains)

        mounted().sends("three")
        turn()
        expect(emptyList<String>(), heard())
        expect(0, root.children.size)
        expect(1, mounted().calls.count { it == "destroy" })
    }

    fun aNewCanvasGetsANewSurface() {
        shows(row(4, "meter", "a=1"))
        val first = mounted()
        shows(row(4, "meter", "a=1", generation = 2))
        expect("destroy", first.calls.last())
        expect(2, ExactAppSurface.opened.size)
        expect(1, root.children.size)
        first.sends("late")
        activity.settle()
        expect(emptyList<String>(), heard())
        shows()
        expect("destroy", mounted().calls.last())
        expect(0, root.children.size)
        expect(null, page.surfaces.singleOrNull())
    }

    private val four = Array(4) { row(it + 4, if (it == 2) "log" else "terminal", "$it") }
    private val fifth = row(8, "terminal", "4")

    fun panesHaveIndependentLives() {
        shows(*four, fifth)
        expect(4, root.children.size)
        val panes = ExactAppSurface.opened.toList()
        panes.forEach { it.listener.onReady() }
        for (id in 4..7) {
            page.drawSurface(SceneNode(id, 1), android.graphics.Canvas(), id * 10f, 80f, null)
        }
        expect(listOf(40, 50, 60, 70), page.surfaces.map { it.texture.width })
        val why = "At most 4 app surfaces can be mounted at a time. Remove one before showing \"terminal\"."
        expect(listOf("8 error $why"), heard())
        panes.first().answer = ExactWorldSurface.POST_FULL
        Native.posts.addLast(arrayOf("terminal", "all"))
        shows(fifth, four[3], four[2], row(5, "terminal", "changed"), four[0])
        expect(emptyList<String>(), heard())
        expect(listOf("args changed", "post all"), panes[1].calls.takeLast(2))
        expect("args 2", panes[2].calls.last())
        expect(listOf("args 3", "post all"), panes[3].calls.takeLast(2))
        panes[1].sends("second")
        panes[3].sends("fourth")
        activity.settle()
        expect(listOf("5 message second", "7 message fourth"), heard())
        shows(fifth, *four.drop(1).toTypedArray())
        expect("destroy", panes.first().calls.last())
        expect(3, root.children.size)
        shows(*four.drop(1).toTypedArray(), row(8, "terminal", "", generation = 2))
        expect(5, ExactAppSurface.opened.size)
        panes[1].listener.onFailure("lost")
        activity.settle()
        expect(listOf("5 error lost"), heard())
        shows(*four, row(8, "terminal", "", generation = 2))
        expect(4, root.children.size)
        host.onDestroy()
        for (pane in ExactAppSurface.opened) expect(1, pane.calls.count { it == "destroy" })
    }

    fun aPaneTakesThePlaceOfOneThatTheSameTurnRemoves() {
        shows(*four)
        val first = ExactAppSurface.opened.first()
        shows(*four.drop(1).toTypedArray(), fifth)
        expect(emptyList<String>(), heard())
        expect(5, ExactAppSurface.opened.size)
        expect("destroy", first.calls.last())
        expect(4, root.children.size)
    }

    fun aFailedPaneLeavesItsPlaceBeforeItsViewGoes() {
        shows(*four)
        SurfaceNative.shown = four.toList() + fifth
        SurfaceNative.scene = SurfaceNative.shown
        queue.drainOnOwner(1L, host) {}
        ExactAppSurface.opened[1].listener.onFailure("lost")
        // The turn reaches the main thread before the failed pane is detached.
        activity.onMain.removeFirst()()
        activity.settle()
        expect(listOf("5 error lost"), heard())
        expect(5, ExactAppSurface.opened.size)
        expect(4, root.children.size)
    }

    fun aRefusalWaitsForItsCanvas() {
        SurfaceNative.shown = four.toList() + fifth
        turn()
        expect(emptyList<String>(), heard())
        SurfaceNative.scene = SurfaceNative.shown
        turn()
        expect(1, heard().size)
    }

    fun aRefusalOfACanvasThatIsGoneEnds() {
        SurfaceNative.shown = four.toList() + fifth
        turn()
        shows(*four)
        SurfaceNative.asked = 0
        turn()
        expect(0, SurfaceNative.asked)
    }

    fun aMessageThatNoSurfaceTakesIsLogged() {
        Native.posts.addLast(arrayOf("terminal"))
        Native.posts.addLast(arrayOf("terminal", "x"))
        shows(row(4, "meter", ""))
        mounted().answer = ExactWorldSurface.POST_FULL
        Native.posts.addLast(arrayOf("meter", "y"))
        turn()
        expect(
            listOf(
                "Exact: Expected a surface name and message from the session.",
                "Exact: a message for surface terminal was dropped: the surface is not mounted",
                "Exact: a message for surface meter was dropped: its earlier messages wait",
            ),
            Log.lines,
        )
    }

    fun theSurfaceFollowsTheActivity() {
        shows(row(4, "meter", ""))
        mounted().calls.clear()
        host.onPause()
        host.onStop()
        host.onTrimMemory(20)
        host.onDestroy()
        expect(listOf("pause", "stop", "trim 20", "destroy"), mounted().calls)
        shows(row(6, "meter", ""))
        expect(1, ExactAppSurface.opened.size)
    }

    fun onlyTheCurrentPictureCanBecomeReady() {
        shows(row(4, "meter", ""))
        val first = mounted()
        expect(false, page.surfaces.singleOrNull()?.ready == true)
        first.listener.onReady()
        expect(true, page.surfaces.singleOrNull()?.ready == true)
        shows(row(4, "meter", "", generation = 2))
        expect(false, page.surfaces.singleOrNull()?.ready == true)
        first.listener.onReady()
        expect(false, page.surfaces.singleOrNull()?.ready == true)
        mounted().listener.onReady()
        first.listener.onFailure("late")
        activity.settle()
        expect(true, page.surfaces.singleOrNull()?.ready == true)
        mounted().listener.onFailure("lost")
        mounted().listener.onFailure("again")
        activity.settle()
        expect(listOf("4 error lost"), heard())
        expect(0, root.children.size)
        expect(false, page.surfaces.singleOrNull()?.ready == true)
    }

    fun aPageThatStartsBeforeTheViewsShowsItsSurface() {
        val (early, activity) = ExactWorldHost() to ExactActivity()
        SurfaceNative.shown = listOf(row(4, "meter", "a=1"))
        ExactWorldPostQueue().drainOnOwner(1L, early) {}
        expect(0, ExactAppSurface.opened.size)
        early.attach(activity, root, ExactCanvasView(), { _, _ -> })
        activity.settle()
        expect(listOf("args a=1", "focus false"), mounted().calls)
    }

    private fun expect(expected: Any?, actual: Any?) =
        check(expected == actual) { "expected $expected, got $actual" }
}

fun main() {
    SurfaceHostTest().aCachedParentNeverReplaysTheTexture()
    SurfaceHostTest().theSurfaceTracksTheCanvasAndItsClip()
    SurfaceHostTest().aSurfaceGetsItsArgumentsBeforeWhatThePageSends()
    SurfaceHostTest().thePageHearsEachTextOnceItHasTheCanvas()
    SurfaceHostTest().aNewCanvasGetsANewSurface()
    SurfaceHostTest().panesHaveIndependentLives()
    SurfaceHostTest().aPaneTakesThePlaceOfOneThatTheSameTurnRemoves()
    SurfaceHostTest().aFailedPaneLeavesItsPlaceBeforeItsViewGoes()
    SurfaceHostTest().aRefusalWaitsForItsCanvas()
    SurfaceHostTest().aRefusalOfACanvasThatIsGoneEnds()
    SurfaceHostTest().aMessageThatNoSurfaceTakesIsLogged()
    SurfaceHostTest().theSurfaceFollowsTheActivity()
    SurfaceHostTest().onlyTheCurrentPictureCanBecomeReady()
    SurfaceHostTest().aPageThatStartsBeforeTheViewsShowsItsSurface()
    println("SurfaceHostTest passed")
}
