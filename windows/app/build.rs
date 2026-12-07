//! Значок і опис у Voice.exe (лише коли збираємо на Windows для Windows — там є rc.exe).
fn main() {
    println!("cargo:rerun-if-changed=assets/voice.ico");
    let target_windows = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    if target_windows && cfg!(windows) {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("assets/voice.ico");
        r.set("FileDescription", "Voice — диктовка");
        r.set("ProductName", "Voice");
        r.set("OriginalFilename", "Voice.exe");
        if let Err(e) = r.compile() {
            println!("cargo:warning=значок не вбудовано: {e}");
        }
    }
}
