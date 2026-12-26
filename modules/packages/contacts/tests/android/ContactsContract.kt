package android.provider

import android.net.Uri

object ContactsContract {
    object Contacts {
        @JvmField val CONTENT_URI = Uri("contacts")
        const val LOOKUP_KEY = "lookup"
        const val DISPLAY_NAME_PRIMARY = "display_name"
    }

    object Data {
        const val MIMETYPE = "mimetype"
        const val DATA1 = "data1"
    }

    object CommonDataKinds {
        object StructuredName { const val CONTENT_ITEM_TYPE = "name" }
        object Phone {
            @JvmField val CONTENT_URI = Uri("phones")
            const val CONTENT_ITEM_TYPE = "phone"
        }
        object Email {
            @JvmField val CONTENT_URI = Uri("emails")
            const val CONTENT_ITEM_TYPE = "email"
        }
    }
}
