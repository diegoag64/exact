package android.content

import android.credentials.CredentialManager

open class Context {
    /** Null on a device without the service. */
    var credentials: CredentialManager? = CredentialManager()

    @Suppress("UNCHECKED_CAST")
    fun <T> getSystemService(type: Class<T>): T? = credentials.also { check(type == CredentialManager::class.java) } as T?
}
