package exact.android

import android.widget.OverScroller
import java.nio.ByteBuffer
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlin.math.sign

internal const val SCROLL_SNAP = true
// UIKit's own paging ignores 200 and follows 300.
private const val FLICK_SPEED = 250f

open class ScrollSnapHost : ScrollZoomHost() {
    internal class Port(
        val axes: Int, val mandatory: Boolean, val top: Float, val right: Float, val bottom: Float, val left: Float,
    )

    internal class Area(
        val xAlign: Int, val yAlign: Int, val stop: Boolean, val x: Float, val y: Float, val width: Float, val height: Float,
    )

    /** The areas at which a scroller rests, or 0 on an axis where it rests at none. */
    private class Rest(val generation: Int, var x: Int, var y: Int)

    internal val snapPorts = HashMap<Int, Port>()
    private val rests = HashMap<Int, Rest>()
    // Scrollers that moved with their stop, until the canvas that shows them reports the offset.
    private val kept = LinkedHashMap<Int, ScrollOwner>()
    // A node can change its nearest scroller without changing its id.
    private val owners = HashMap<Int, Int>()
    internal val snapAreas = HashMap<Int, MutableMap<Int, Area>>()
    private var dragOwner: Any? = null
    private var dragAcross = false
    private var settling = false
    private var dragFrom = Float.NaN
    private var dragStart = Float.NaN
    // The shift of the content when the drag began. The drag's offsets move with it.
    private var dragShift = 0f
    private var pixel = 0f
    // Where the fling that runs ends, before its content shifts, or NaN.
    private var glideEnd = Float.NaN

    /** How far the content has shifted along y during the fling, like `SceneNode.glideX`. */
    internal var glideY = 0f
        private set

    internal fun clearSnap() {
        snapPorts.clear()
        owners.clear()
        snapAreas.clear()
    }

    internal fun removeSnap(id: Int) {
        snapPorts.remove(id)
        val owner = owners.remove(id) ?: return
        val group = snapAreas.getValue(owner)
        group.remove(id)
        if (group.isEmpty()) snapAreas.remove(owner)
    }

    internal fun readSnap(id: Int, geometry: Int, buf: ByteBuffer) {
        removeSnap(id)
        if (geometry and 32 != 0) {
            val axes = buf.get().toInt()
            val mandatory = buf.get().toInt()
            check(axes in 1..3 && mandatory in 0..1)
            val port = Port(axes, mandatory != 0, buf.float, buf.float, buf.float, buf.float)
            check(port.top.isFinite() && port.right.isFinite() && port.bottom.isFinite() && port.left.isFinite())
            snapPorts[id] = port
        }
        if (geometry and 64 != 0) {
            val owner = buf.int
            val x = buf.get().toInt()
            val y = buf.get().toInt()
            val stop = buf.get().toInt()
            check(owner != 0 && x in 0..3 && y in 0..3 && x + y > 0 && stop in 0..1)
            val area = Area(x, y, stop != 0, buf.float, buf.float, buf.float, buf.float)
            check(area.x.isFinite() && area.y.isFinite() && area.width.isFinite() && area.height.isFinite())
            check(area.width >= 0f && area.height >= 0f)
            owners[id] = owner
            snapAreas.getOrPut(owner) { HashMap() }[id] = area
        }
    }

    // A write can move away and back between touch-down and axis lock.
    internal fun cancelSnapSettle(node: SceneNode? = null, x: Boolean = true, y: Boolean = true) {
        rests[node?.id]?.let {
            if (x) it.x = 0
            if (y) it.y = 0
        }
        if (node != null && node.inputToken !== dragOwner) return
        val written = if (dragAcross) x else y
        if (written) settling = false
    }

    internal fun beginSnap(node: SceneNode, across: Boolean, scroller: OverScroller, density: Float) {
        val owner = node.inputIdentity()
        val offset = if (across) node.scrollX else node.scrollY
        dragFrom = offset
        dragStart = offset
        if (settling && owner === dragOwner && across == dragAcross) {
            val at = if (across) scroller.currX else scroller.currY
            val end = if (across) scroller.finalX else scroller.finalY
            val moved = shift(node, across)
            if (at != end && at == ((offset - moved) * density).roundToInt()) dragFrom = end / density + moved
        }
        dragShift = shift(node, across)
        settling = false
        dragOwner = owner
        dragAcross = across
        pixel = 1f / density
    }

    internal fun beginGlide(scroller: OverScroller, density: Float) {
        glideEnd = (if (dragAcross) scroller.finalX else scroller.finalY) / density
        glideY = 0f
    }

    internal fun endGlide() {
        glideEnd = Float.NaN
    }

    private fun shift(node: SceneNode, across: Boolean) = if (across) node.glideX else glideY

    private fun drags(node: SceneNode, across: Boolean) =
        dragOwner != null && node.inputToken === dragOwner && across == dragAcross

    /** The offset of a scroller, or where its fling ends. */
    private fun offset(node: SceneNode, across: Boolean) = when {
        !glideEnd.isNaN() && drags(node, across) -> glideEnd + shift(node, across)
        across -> node.scrollX
        else -> node.scrollY
    }

    internal fun Port.leading(across: Boolean) = if (across) left else top
    internal fun Port.length(node: SceneNode, across: Boolean) =
        if (across) node.shownWidth - left - right else node.shownHeight - top - bottom

    /** The offset where an area rests, before the range limits it, or NaN. */
    internal fun Port.stop(area: Area, across: Boolean, length: Float, near: Float): Float {
        val start = (if (across) area.x else area.y) - leading(across)
        val excess = (if (across) area.width else area.height) - length
        val align = if (across) area.xAlign else area.yAlign
        return when {
            align == 0 -> Float.NaN
            // An oversized card can fill the visible interval at more than one offset.
            excess > 0f -> near.coerceIn(start, start + excess)
            align == 1 -> start
            align == 2 -> start + excess
            else -> start + excess / 2
        }
    }

    // At the end of the range several areas can share one offset. The one whose own stop is
    // nearest counts.
    private fun Port.resting(node: SceneNode, across: Boolean): Int {
        val length = length(node, across)
        val group = snapAreas[node.id]
        if (group == null || axes and (if (across) 1 else 2) == 0 || length <= 0f) return 0
        val at = offset(node, across)
        val maximum = if (across) node.maxScrollX else node.maxScrollY
        var best = 0
        var distance = Float.POSITIVE_INFINITY
        for ((id, area) in group) {
            val stop = stop(area, across, length, at)
            if (stop.isNaN() || abs(stop.coerceIn(0f, maximum) - at) > 0.5f) continue
            val delta = abs(stop - at)
            if (delta < distance || (delta == distance && id < best)) {
                best = id
                distance = delta
            }
        }
        return best
    }

    /** Before a revision, notes the stop at which each scroller rests. */
    internal fun holdStops(nodes: Map<Int, SceneNode>, renewed: IntArray) {
        rests.clear()
        for ((id, port) in snapPorts) {
            val node = nodes[id] ?: continue
            if (id in renewed) continue
            val x = port.resting(node, true)
            val y = port.resting(node, false)
            if (x != 0 || y != 0) rests[id] = Rest(node.generation, x, y)
        }
    }

    /**
     * After the revision, a scroller stays at that stop (CSS Scroll Snap 1, section 6.3). A finger
     * or a fling on it goes on from there.
     */
    internal fun keepStops(nodes: Map<Int, SceneNode>, placed: (SceneNode) -> Boolean, moved: (SceneNode) -> Unit) {
        for ((id, rest) in rests) {
            val node = nodes[id]?.takeIf { it.generation == rest.generation } ?: continue
            val port = snapPorts[id] ?: continue
            fun place(across: Boolean, area: Int): Float {
                val at = if (across) node.scrollX else node.scrollY
                val length = port.length(node, across)
                if (area == 0 || length <= 0f || port.axes and (if (across) 1 else 2) == 0) return at
                val from = offset(node, across)
                val maximum = if (across) node.maxScrollX else node.maxScrollY
                val stop = snapAreas[id]?.get(area)?.let { port.stop(it, across, length, from) } ?: Float.NaN
                val shift = when {
                    !stop.isNaN() -> stop.coerceIn(0f, maximum) - from
                    port.mandatory -> nearestStop(node, across, from) - from
                    else -> 0f
                }
                // Display pixels round the offset.
                if (abs(shift) <= 0.5f) return at
                if (drags(node, across)) {
                    if (across) node.glideX += shift else glideY += shift
                }
                return (at + shift).coerceIn(0f, maximum)
            }
            val x = place(true, rest.x)
            // A list that measures its rows again moves the offset with them.
            val y = if (placed(node)) node.scrollY else place(false, rest.y)
            if (x == node.scrollX && y == node.scrollY) continue
            if (node.moveScroll(x, y)) kept[id] = ScrollOwner(node, settled = true)
            moved(node)
        }
        rests.clear()
    }

    /** Hands out the scrollers that moved with their stop and that a canvas shows. */
    internal fun takeKeptStops(nodes: Map<Int, SceneNode>, shown: (SceneNode) -> Boolean): Map<Int, ScrollOwner>? {
        if (kept.isEmpty()) return null
        kept.entries.removeAll { (id, owner) -> nodes[id]?.let(owner::matches) != true }
        val due = kept.filterKeys { shown(nodes.getValue(it)) }
        kept.keys.removeAll(due.keys)
        return due
    }

    internal fun nearestStop(node: SceneNode, across: Boolean, at: Float): Float {
        val held = settling
        return snapTarget(node, across, at, free = true).also { settling = held }
    }

    /** `speed` is the speed of the offset at the release, in points a second. */
    internal fun snapTarget(node: SceneNode, across: Boolean, projected: Float, speed: Float = 0f, free: Boolean = false): Float {
        val port = snapPorts[node.id] ?: return projected
        val group = snapAreas[node.id] ?: return projected
        val axis = if (across) 1 else 2
        if (port.axes and axis == 0) return projected
        val length = port.length(node, across)
        if (length <= 0f) return projected
        val maximum = if (across) node.maxScrollX else node.maxScrollY
        val sameDrag = !free && dragOwner != null && dragOwner === node.inputToken && across == dragAcross
        val way = if (port.mandatory && sameDrag && abs(speed) > FLICK_SPEED) speed.sign else 0f
        val offset = if (across) node.scrollX else node.scrollY
        // A finger that turned back flicks from the place where it lifts.
        val moved = shift(node, across) - dragShift
        val from = if (way * (offset - dragStart - moved) < 0f) offset else dragFrom + moved
        // The nearest stop on the side of a flick.
        var ahead = Float.NaN
        var first = projected
        var nearest = projected
        var nearestAlways = false
        var distance = Float.POSITIVE_INFINITY
        for (area in group.values) {
            val target = port.stop(area, across, length, projected).coerceIn(0f, maximum)
            if (target.isNaN()) continue
            val start = (if (across) area.x else area.y) - port.leading(across)
            val excess = (if (across) area.width else area.height) - length
            if (area.stop && sameDrag) {
                // Enter an oversized card at its near edge. Allow one pixel for rounding at the starting stop.
                val stop = if (excess <= 0f) target else {
                    (if (projected > from) start else start + excess).coerceIn(0f, maximum)
                }
                // A flick only stops on its own side.
                if (projected > from) {
                    if (way >= 0f && stop > from + pixel && stop < first) first = stop
                } else if (way <= 0f && stop < from - pixel && stop > first) {
                    first = stop
                }
            }
            val delta = abs(target - projected)
            if (way * (target - from) > pixel) {
                val best = abs(ahead - projected)
                if (ahead.isNaN() || delta < best || (delta == best && way * target < way * ahead)) ahead = target
            }
            if (delta < distance || (delta == distance && target < nearest)) {
                nearest = target
                nearestAlways = area.stop
                distance = delta
            } else if (target == nearest && area.stop) {
                nearestAlways = true
            }
        }
        // Count an always stop once, even when the native fling lands on it exactly.
        val snap = port.mandatory || distance <= length / 3
        // So does every stop that a flick turns to.
        settling = first != projected || snap && nearestAlways || !ahead.isNaN()
        if (first != projected) return first
        // A flick turns to the next stop even if its destination falls short of halfway.
        if (!ahead.isNaN()) return ahead
        return if (snap) nearest else projected
    }
}
