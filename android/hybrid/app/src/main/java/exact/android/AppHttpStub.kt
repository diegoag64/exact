@file:Suppress("NOTHING_TO_INLINE", "UNUSED_PARAMETER")
package exact.android

internal const val APP_HTTP = false

internal inline fun installAppHttp(handle: Long, waker: AuthFenceWaker) {}

internal inline fun wakeAppHttp(handle: Long, nowMs: Long): Boolean = false
