package android.os

object Build {
    object VERSION { const val SDK_INT = 36 }
    object VERSION_CODES { const val S = 31 }
}

class Looper {
    var quit = false
    fun quitSafely() { quit = true }

    companion object {
        private val main = Looper()
        fun getMainLooper() = main
        fun myLooper() = main
    }
}

object SystemClock { fun elapsedRealtime() = 0L }

class HandlerThread(name: String) {
    val looper = Looper()
    fun start() {}
}

/** Work runs at once, so that the test decides what happens when. */
class Handler(private val looper: Looper) {
    fun post(task: Runnable): Boolean {
        if (!looper.quit) task.run()
        return !looper.quit
    }
    fun postDelayed(task: Runnable, delay: Long): Boolean = error("Unexpected delay")
    fun removeCallbacks(task: Runnable): Unit = error("Unexpected delay")
}
