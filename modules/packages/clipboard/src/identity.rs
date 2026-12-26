//! Schema identifiers shared with native plan selection without linking the adapter.
pub const PACKAGE_ID: &str = "@exact/clipboard";
pub const CORE: &str = "core";
/// The slice of `writeUrl`.
pub const LINK: &str = "link";
/// The slice of `clipboardKinds`.
pub const KINDS: &str = "kinds";
/// The slice of the call that finds an address without reading the clipboard.
pub const DETECT: &str = "detect";
pub const READ_TEXT: &str = "readText";
pub const HAS_WEB_URL: &str = "hasProbableWebURL";
pub const WRITE_TEXT: &str = "writeText";
pub const WRITE_HTML: &str = "writeHtml";
pub const WRITE_URL: &str = "writeUrl";
pub const CHANGES: &str = "clipboardKinds";
/// The most UTF-8 text that a native host reads from the clipboard.
pub const MAX_READ_BYTES: usize = 1 << 20;
