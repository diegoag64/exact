package exact.android

// A press, a scroll report and a gesture reach the session on its owner thread.

/** Opens the picker of an input, for a press or `showPicker`. Returns whether [node] has one. */
internal fun ExactActivity.openPicker(rev: Long, node: Int, gen: Int): Boolean {
    if (FILE_INPUTS && chooseFiles(node, gen)) return true
    val commit = { value: String ->
        checkInputFrame()
        owner.execute {
            val h = sessionHandle
            if (h == 0L) return@execute
            Native.text(h, rev, node, gen, value, false, nowMs())
            drainOwner()
        }
    }
    if (DATE_PICKERS && scene.showPicker(this, node, gen, darkMode, commit)) return true
    if (!SELECT_MENUS) return false
    val canvas = scene.nodes[node]?.let(dialogHost::sheetCanvasFor) ?: canvasView
    return scene.showMenu(this, node, gen, darkMode, canvas, commit)
}

internal fun ExactActivity.dispatchPressOnOwner(rev: Long, node: Int, gen: Int) {
    endComposition()
    checkInputFrame()
    if ((DATE_PICKERS || SELECT_MENUS || FILE_INPUTS) && openPicker(rev, node, gen)) return
    owner.execute {
        val h = sessionHandle; if (h == 0L) return@execute
        externalLink.dispatchPress(this, appHandle, h, rev, node, gen, nowMs())
        drainOwner()
    }
}

internal fun ExactActivity.dispatchScrollReportOnOwner(targetCanvas: ExactCanvasView, nodeId: Int, offset: Float) {
    owner.post {
        val h = sessionHandle
        if (h == 0L) return@post
        scrollWakeCount += 1
        Native.scroll(h, nodeId, offset, nowMs())
        val outcome = drainOwner()
        val hadDelta = outcome != DrainOutcome.IDLE
        val lo: Float
        val hi: Float
        if (!hadDelta && Native.quietInterval(h, nodeId, quietScratch)) {
            lo = quietScratch[0]
            hi = quietScratch[1]
        } else {
            lo = Float.POSITIVE_INFINITY
            hi = Float.NEGATIVE_INFINITY
        }
        postOwnerResult {
            if (!activityDestroyed) targetCanvas.onScrollReportComplete(nodeId, hadDelta, lo, hi)
        }
    }
}

internal fun ExactActivity.dispatchGestureCommitOnOwner(
    targetCanvas: ExactCanvasView,
    rev: Long,
    node: Int,
    gen: Int,
    wireKind: Int,
    payload: String,
) {
    if (KEY_SURFACES && wireKind == KEY) return dispatchKeyOnOwner(targetCanvas, rev, node, gen, payload)
    if (wireKind == ACTIVATE) endComposition()
    val settled = targetCanvas.releaseSettlement(node, wireKind)
    checkInputFrame()
    owner.execute {
        val h = sessionHandle
        if (h != 0L) {
            if (PRESS_DETAIL && pointerPress(wireKind, payload)) {
                externalLink.dispatchPress(this, appHandle, h, rev, node, gen, nowMs(), payload)
                drainOwner()
                return@execute
            }
            val ok = Native.nativeEvent(h, rev, node, gen, wireKind, payload, nowMs())
            if (wireKind == 17 && !ok) postOwnerResult { targetCanvas.rejectReorderHold() }
            if (settled != null && (ok || wireKind != TRANSFORM_RELEASE)) {
                drainOwnerAndNotifyUi(settled)
            } else {
                drainOwner()
            }
        }
    }
}
