package dev.exact.shell

import android.app.Activity

open class ExactWorldSurface(activity: Activity, val name: String, val listener: Listener) {
    interface Listener {
        fun onReady()

        fun onFailure(message: String)

        fun onRecord(json: String)
    }

    val calls = ArrayList<String>()
    var answer = POST_ACCEPTED

    init {
        check(activity.javaClass.simpleName == "ExactActivity")
    }

    fun postMessage(text: String) = answer.also { if (it == POST_ACCEPTED) calls.add("post $text") }

    fun onStart() = note("start")

    fun onStop() = note("stop")

    fun onPause() = note("pause")

    fun onResume() = note("resume")

    fun onDestroy() = note("destroy")

    fun onWindowFocusChanged(hasFocus: Boolean) = note("focus $hasFocus")

    fun onTrimMemory(level: Int) = note("trim $level")

    protected fun note(call: String) {
        calls.add(call)
    }

    companion object {
        const val POST_ACCEPTED = 0
        const val POST_FULL = 1
        const val POST_OVERSIZED = 2
        const val POST_CLOSED = 3
    }
}

class ExactAppSurface(activity: Activity, name: String, listener: Listener, private val heard: Runnable, glyphs: Any) :
    ExactWorldSurface(activity, name, listener) {
    interface Glyphs {
        fun draw(name: String, weight: Int, italic: Boolean, size: Float, text: String?): ByteArray?
    }
    private val messages = ArrayDeque<String>()

    init {
        opened.add(this)
    }

    fun setArgs(args: ByteArray) = note("args ${String(args)}")

    fun takeMessage(): String? = messages.removeFirstOrNull()

    /** The app's type sends `text`. */
    fun sends(text: String) {
        messages.addLast(text)
        heard.run()
    }

    companion object {
        val opened = ArrayList<ExactAppSurface>()
    }
}
