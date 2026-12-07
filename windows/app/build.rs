//! Значок і опис у Voice.exe (лише коли збираємо на Windows для Windows — там є rc.exe)
//! і спільна таблиця перекладів shared/i18n/strings.json (її пише Mac-версія; поки її немає — порожня таблиця).
fn main() {
    println!("cargo:rerun-if-changed=assets/voice.ico");
    shared_strings();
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

/// ../../shared/i18n/strings.json → $OUT_DIR/strings.json (i18n.rs вбудовує його через include_str!).
fn shared_strings() {
    let src = std::path::Path::new("../../shared/i18n/strings.json");
    println!("cargo:rerun-if-changed=../../shared/i18n/strings.json");
    println!("cargo:rerun-if-changed=../../i18n");
    let text = std::fs::read_to_string(src).unwrap_or_else(|_| {
        println!("cargo:warning=i18n/strings.json немає — спільних перекладів не буде, лише i18n/strings-windows.json");
        "{}".into()
    });
    let out = std::path::Path::new(&std::env::var("OUT_DIR").unwrap_or_default()).join("strings.json");
    if std::fs::read_to_string(&out).ok().as_deref() != Some(text.as_str()) {
        std::fs::write(&out, text).expect("OUT_DIR");
    }
}
