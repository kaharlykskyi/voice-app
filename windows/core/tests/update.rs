//! Оновлення від початку до кінця, без GitHub: VOICE_UPDATE_URL → локальний JSON і локальний «встановлювач»
//! (file:// і http://127.0.0.1), перевірка версії, завантаження з відсотками, розмір і SHA-256.
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use voice_core::update::{self, check, download, installer_path, sha256_hex, update_url, ASSET_NAME};

fn temp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("voice-update-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn fake_installer() -> Vec<u8> {
    (0..300_000u32).map(|i| (i * 7 % 251) as u8).collect()
}

fn release_json(version: &str, url: &str, size: usize, digest: Option<&str>) -> String {
    let digest = digest.map(|d| format!(r#", "digest": "sha256:{d}""#)).unwrap_or_default();
    format!(
        r#"{{"tag_name": "v{version}", "html_url": "https://github.com/kaharlykskyi/voice-app/releases/tag/v{version}",
            "assets": [{{"name": "Voice-macOS.dmg", "browser_download_url": "{url}.dmg", "size": 1}},
                       {{"name": "{ASSET_NAME}", "browser_download_url": "{url}", "size": {size}{digest}}}]}}"#
    )
}

/// file:///tmp/x чи file:///C:/Users/x — з прямими косими (зворотні з шляхів Windows зламали б JSON).
fn file_url(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    if s.starts_with('/') {
        format!("file://{s}")
    } else {
        format!("file:///{s}")
    }
}

#[test]
fn local_files_end_to_end() {
    let dir = temp_dir("file");
    let exe = fake_installer();
    let src = dir.join("Voice-Windows-Setup.exe");
    std::fs::write(&src, &exe).unwrap();
    let json = dir.join("latest.json");
    std::fs::write(&json, release_json("9.9.0", &file_url(&src), exe.len(), Some(&sha256_hex(&exe)))).unwrap();

    // VOICE_UPDATE_URL замінює адресу GitHub (лише цей тест чіпає змінну)
    std::env::set_var("VOICE_UPDATE_URL", file_url(&json));
    let url = update_url();
    std::env::remove_var("VOICE_UPDATE_URL");
    assert_eq!(url, file_url(&json));
    assert_eq!(update_url(), update::RELEASES_URL);

    // та сама чи новіша — нічого; старіша — є оновлення
    assert_eq!(check(&url, "9.9.0").unwrap(), None);
    assert_eq!(check(&url, "10.0.0").unwrap(), None);
    let rel = check(&url, "1.2.0").unwrap().expect("є новіша");
    assert_eq!(rel.version, "9.9.0");
    assert!(check(&url, "9.9.0-dev").unwrap().is_some());

    let dest = dir.join("out.exe");
    let mut seen = Vec::new();
    download(&rel.asset, &dest, &mut |done, total| seen.push(update::percent(done, total))).unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), exe);
    assert_eq!(seen.first(), Some(&0));
    assert_eq!(seen.last(), Some(&100));
    assert!(seen.windows(2).all(|w| w[0] <= w[1]));

    // інший SHA-256 — помилка, файл видалено
    let mut bad = rel.asset.clone();
    bad.sha256 = Some(sha256_hex(b"something else"));
    let e = download(&bad, &dest, &mut |_, _| {}).unwrap_err();
    assert!(e.contains("SHA-256"), "{e}");
    assert!(!dest.exists());

    // розмір не той (менший і більший) — помилка, файл видалено
    let mut short = rel.asset.clone();
    short.size += 10;
    assert!(download(&short, &dest, &mut |_, _| {}).is_err());
    assert!(!dest.exists());
    let mut long = rel.asset.clone();
    long.size -= 10;
    long.sha256 = None;
    assert!(download(&long, &dest, &mut |_, _| {}).is_err());
    assert!(!dest.exists());

    // без digest — перевіряється лише розмір
    let mut plain = rel.asset.clone();
    plain.sha256 = None;
    download(&plain, &dest, &mut |_, _| {}).unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), exe);

    // немає файлу — помилка, нічого не лишається
    let mut gone = rel.asset.clone();
    gone.url = file_url(&dir.join("missing.exe"));
    assert!(download(&gone, &dest, &mut |_, _| {}).is_err());
    assert!(!dest.exists());

    let _ = std::fs::remove_dir_all(&dir);
}

/// Найпростіший HTTP-сервер: віддає (шлях → (код, тіло)) стільки разів, скільки запитів.
fn serve(routes: Vec<(&'static str, u16, Vec<u8>)>, requests: usize) -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    std::thread::spawn(move || {
        for s in l.incoming().take(requests) {
            let mut s = s.unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut first = String::new();
            r.read_line(&mut first).unwrap();
            loop {
                let mut h = String::new();
                if r.read_line(&mut h).unwrap() == 0 || h == "\r\n" {
                    break;
                }
            }
            let path = first.split_whitespace().nth(1).unwrap_or("/").to_string();
            let (code, body) = routes.iter().find(|(p, _, _)| *p == path).map(|(_, c, b)| (*c, b.clone())).unwrap_or((404, Vec::new()));
            let head = format!("HTTP/1.1 {code} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = s.write_all(head.as_bytes());
            let _ = s.write_all(&body);
        }
    });
    format!("http://{addr}")
}

#[test]
fn local_http_end_to_end() {
    let exe = fake_installer();
    // адреса сервера потрібна в JSON, тож JSON віддає другий сервер
    let files = serve(vec![("/Voice-Windows-Setup.exe", 200, exe.clone())], 1);
    let exe_url = format!("{files}/Voice-Windows-Setup.exe");
    let json = release_json("1.3.0", &exe_url, exe.len(), Some(&sha256_hex(&exe)));
    let api = serve(vec![("/latest", 200, json.into_bytes()), ("/limited", 403, b"{}".to_vec())], 2);

    let rel = check(&format!("{api}/latest"), "1.2.0").unwrap().expect("є новіша");
    assert_eq!(rel.version, "1.3.0");
    assert_eq!(rel.asset.url, exe_url);
    let e = check(&format!("{api}/limited"), "1.2.0").unwrap_err();
    assert!(e.contains("403"), "{e}");

    let dir = temp_dir("http");
    let dest = dir.join("setup.exe");
    let mut last = (0, 0);
    download(&rel.asset, &dest, &mut |d, t| last = (d, t)).unwrap();
    assert_eq!(last, (exe.len() as u64, exe.len() as u64));
    assert_eq!(std::fs::read(&dest).unwrap(), exe);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn installer_goes_to_temp() {
    let p = installer_path("1.3.0");
    assert_eq!(p.file_name().unwrap(), "Voice-Windows-Setup-1.3.0.exe");
    assert_eq!(p.parent().unwrap(), std::env::temp_dir());
}
