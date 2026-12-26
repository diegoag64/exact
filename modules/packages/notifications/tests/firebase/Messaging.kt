package com.google.firebase.messaging

import android.app.Service
import com.google.android.gms.tasks.Task
import com.google.firebase.FirebaseApp

object FirebaseMessaging {
    /** The token of this installation, or null while Firebase cannot be reached. */
    var current: String? = "first"
    var asked = 0

    fun getInstance() = apply { check(FirebaseApp.starts > 0) { "Default FirebaseApp is not initialized" } }
    val token: Task<String>
        get() = Task(runCatching { checkNotNull(current) { "SERVICE_NOT_AVAILABLE" } }).also { asked++ }
    fun deleteToken(): Task<Void?> = Task<Void?>(Result.success(null)).also { current = null }
}

open class FirebaseMessagingService : Service() {
    override fun onCreate() { FirebaseMessaging.getInstance() }
    open fun onMessageReceived(message: RemoteMessage) = Unit
}

class RemoteMessage(val messageId: String, val data: Map<String, String> = emptyMap(), val notification: Notification? = null) {
    class Notification(val title: String?, val body: String?, val channelId: String? = null, val tag: String? = null)
}
