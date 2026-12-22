#[cfg(windows)]
mod windows;

#[cfg(windows)]
fn main() -> Result<(), String> {
    windows::run()
}

#[cfg(not(windows))]
fn main() -> Result<(), String> {
    Err("Koma requires Windows Graphics Capture".into())
}
