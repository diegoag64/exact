// The test executables need the same Windows compatibility settings as the
// app. They affect even the word boundaries a system control reports.
pub fn embed(input: &str) {
    if std::env::var("TARGET").is_ok_and(|t| t.ends_with("-windows-msvc")) {
        println!("cargo:rerun-if-changed={input}");
        let path = std::path::absolute(input).expect("Windows application manifest");
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", path.display());
    }
}
