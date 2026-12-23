// The test executables need the same Windows compatibility settings as the
// app. They affect even the word boundaries a system control reports.
pub fn main() {
    if std::env::var("TARGET").is_ok_and(|t| t.ends_with("-windows-msvc")) {
        let host = env!("CARGO_PKG_NAME") == "exact-windows";
        let dir = if host { "." } else { ".." };
        let path = std::path::absolute(dir).unwrap().join("Exact.manifest");
        println!("cargo:rerun-if-changed={}", path.display());
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", path.display());
    }
}
