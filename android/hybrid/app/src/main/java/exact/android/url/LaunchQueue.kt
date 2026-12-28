package exact.android

/** An image or a copy of a file takes longer than a link. Keep later launches behind it, even across turns. */
open class LaunchQueueActivity : CaptureActivity() {
    private val waiting = ArrayDeque<() -> Unit>()
    internal var preparing = false

    internal fun inLaunchOrder(launch: () -> Unit) {
        if (preparing) waiting.addLast(launch) else launch()
    }

    override fun onDestroy() {
        waiting.clear()
        super.onDestroy()
    }

    internal fun finishLaunch() {
        preparing = false
        while (!preparing) (waiting.removeFirstOrNull() ?: break).invoke()
    }
}
