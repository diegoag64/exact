package android.webkit;

public final class MimeTypeMap {
    public static MimeTypeMap getSingleton() { return new MimeTypeMap(); }
    public String getMimeTypeFromExtension(String extension) {
        return extension.equals("pdf") ? "application/pdf" : null;
    }
}
