package exact.android

import android.app.Activity
import java.nio.ByteBuffer
import java.nio.ByteOrder

class SurfaceGlyphs(fonts: ExactFontRegistry)
class ExactFontRegistry
class Primitives { val measurer = Measurer() }
class Measurer { val fonts = ExactFontRegistry() }

abstract class KeyCanvas(context: android.content.Context) : android.view.View(context) {
    var paint: (android.graphics.Canvas) -> Unit = {}
    override fun draw(canvas: android.graphics.Canvas) = paint(canvas)
}

class ExactCanvasView : SurfaceCanvas(android.content.Context()) {
    val scene = Scene()
    val primitives = Primitives()
}

class Scene {
    var parent = 2
    fun markAncestors(id: Int, into: MutableSet<Int>) {
        check(id == 4)
        into.add(parent)
    }
    var dirty = 0
    fun markEnclosingRowDirty(id: Int) { dirty = id }
}

class SceneNode(val id: Int, val generation: Int)

/** Both threads of the host are lists that the test empties. */
class ExactActivity : Activity() {
    val onOwner = ArrayDeque<() -> Unit>()
    val onMain = ArrayDeque<() -> Unit>()
    val owner = Owner()
    var sessionHandle = 1L
    var drains = 0

    inner class Owner {
        fun execute(run: () -> Unit) = onOwner.addLast(run)
    }

    fun postOwnerResult(run: () -> Unit) = onMain.addLast(run)

    fun drainOwner() {
        drains++
    }

    fun nowMs() = 7L

    /** Runs what waits on both threads, the owner's first. */
    fun settle() {
        while (true) (onOwner.removeFirstOrNull() ?: onMain.removeFirstOrNull() ?: return)()
    }
}

/** The page: the canvases it shows, what it posts, and what it hears. */
internal object SurfaceNative {
    var shown: List<ShownSurface> = emptyList()
        set(value) {
            field = value
            changed = true
        }
    var changed = false

    /** The canvases of the scene that the host took last. */
    var scene: List<ShownSurface> = emptyList()
    val heard = ArrayList<String>()
    var asked = 0

    fun takeShown(session: Long): ByteArray? {
        check(session == 1L)
        if (!changed) return null
        changed = false
        val size = shown.sumOf { 16 + it.name.length + it.args.size }
        val rows = ByteBuffer.allocate(size).order(ByteOrder.LITTLE_ENDIAN)
        for (row in shown) {
            rows.putInt(row.node).putInt(row.generation)
            for (field in listOf(row.name.toByteArray(), row.args)) rows.putInt(field.size).put(field)
        }
        return rows.array()
    }

    fun report(session: Long, node: Int, generation: Int, failed: Boolean, text: String, nowMs: Long): Boolean {
        check(session == 1L && nowMs == 7L)
        check(++asked < 100) { "The host asks without an end." }
        if (scene.none { it.node == node && it.generation == generation }) return false
        heard.add("$node ${if (failed) "error" else "message"} $text")
        return true
    }
}

object Native {
    val posts = ArrayDeque<Array<String>>()

    fun takeSurfaceMessage(session: Long): Array<String>? {
        check(session == 1L)
        return posts.removeFirstOrNull()
    }
}
