package android.content;

import android.net.Uri;

public record ContentResolver(ContentProvider provider) {
    public String getType(Uri uri) { return provider.getType(uri); }
}
