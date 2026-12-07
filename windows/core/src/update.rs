//! Оновлення (як на Mac): остання версія з GitHub Releases, порівняння з поточною, завантаження встановлювача
//! з перевіркою розміру й SHA-256. Без прив'язки до системи; встановлює вже програма (на Windows — Inno Setup тихо).
//! Для перевірок VOICE_UPDATE_URL замінює адресу GitHub: той самий JSON, можна file://… чи http://127.0.0.1…
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Останній випуск (без чернеток і попередніх).
pub const RELEASES_URL: &str = "https://api.github.com/repos/kaharlykskyi/voice-app/releases/latest";
/// Сторінка випусків — «Завантажити вручну», якщо адреси випуску немає.
pub const RELEASES_PAGE: &str = "https://github.com/kaharlykskyi/voice-app/releases/latest";
/// Встановлювач для Windows серед файлів випуску.
pub const ASSET_NAME: &str = "Voice-Windows-Setup.exe";
/// Перша перевірка — через 10 с після старту, далі кожні 6 год.
pub const FIRST_CHECK_SECONDS: f64 = 10.0;
pub const CHECK_EVERY_SECONDS: f64 = 6.0 * 3600.0;

/// Поточна версія: VOICE_VERSION (CI ставить його з мітки випуску), інакше версія з Cargo.toml.
pub fn current_version() -> &'static str {
    match option_env!("VOICE_VERSION").map(str::trim).filter(|v| !v.is_empty()) {
        Some(v) => v.strip_prefix(['v', 'V']).unwrap_or(v),
        None => env!("CARGO_PKG_VERSION"),
    }
}

/// Звідки брати відомості про випуск: VOICE_UPDATE_URL (для перевірок) або GitHub.
pub fn update_url() -> String {
    std::env::var("VOICE_UPDATE_URL").ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| RELEASES_URL.into())
}

// MARK: - Версії

/// major.minor.patch і, можливо, позначка попередньої версії («-dev»): вона нижча за ту саму без позначки.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub nums: [u64; 3],
    pub pre: Option<String>,
}

impl Version {
    /// «v1.3.0», «1.3», «1.3.0-dev», «1.3.0+build» (збірка не враховується); незрозуміле — None.
    pub fn parse(s: &str) -> Option<Version> {
        let s = s.trim();
        let s = s.strip_prefix(['v', 'V']).unwrap_or(s);
        let s = s.split('+').next().unwrap_or("");
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, Some(p.to_string()).filter(|p| !p.is_empty())),
            None => (s, None),
        };
        let parts: Vec<&str> = core.split('.').collect();
        if parts.len() > 3 {
            return None;
        }
        let mut nums = [0u64; 3];
        for (i, p) in parts.iter().enumerate() {
            nums[i] = p.parse().ok()?;
        }
        Some(Version { nums, pre })
    }
}

impl Ord for Version {
    fn cmp(&self, o: &Self) -> Ordering {
        self.nums.cmp(&o.nums).then_with(|| match (&self.pre, &o.pre) {
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some(a), Some(b)) => a.cmp(b),
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

/// Чи `candidate` новіша за `current` (незрозуміла будь-яка з двох — ні).
pub fn is_newer(candidate: &str, current: &str) -> bool {
    matches!((Version::parse(candidate), Version::parse(current)), (Some(a), Some(b)) if a > b)
}

// MARK: - Випуск

/// Файл випуску: звідки брати, скільки байтів і SHA-256 (якщо GitHub його дав).
#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
    /// 64 шістнадцяткові символи, малими
    pub sha256: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    /// без «v»: «1.3.0»
    pub version: String,
    /// сторінка випуску («Що нового», «Завантажити вручну»)
    pub page: String,
    pub asset: Asset,
}

/// Відповідь GitHub (releases/latest) → випуск із файлом `asset_name`.
pub fn parse_release(json: &[u8], asset_name: &str) -> Result<Release, String> {
    let v: serde_json::Value = serde_json::from_slice(json).map_err(|e| format!("незрозуміла відповідь: {e}"))?;
    let tag = v["tag_name"].as_str().map(str::trim).filter(|s| !s.is_empty()).ok_or("немає tag_name")?;
    let version = tag.strip_prefix(['v', 'V']).unwrap_or(tag).to_string();
    if Version::parse(&version).is_none() {
        return Err(format!("незрозуміла версія «{tag}»"));
    }
    let page = v["html_url"].as_str().filter(|s| !s.is_empty()).unwrap_or(RELEASES_PAGE).to_string();
    let a = v["assets"]
        .as_array()
        .and_then(|list| list.iter().find(|a| a["name"].as_str() == Some(asset_name)))
        .ok_or_else(|| format!("у випуску {version} немає {asset_name}"))?;
    let url = a["browser_download_url"].as_str().filter(|s| !s.is_empty()).ok_or("немає browser_download_url")?;
    let size = a["size"].as_u64().filter(|s| *s > 0).ok_or("немає розміру файлу")?;
    let sha256 = a["digest"].as_str().and_then(parse_digest);
    Ok(Release { version, page, asset: Asset { name: asset_name.into(), url: url.into(), size, sha256 } })
}

/// «sha256:<hex>» → hex малими; інший алгоритм чи зіпсоване — None (тоді перевіряється лише розмір).
fn parse_digest(d: &str) -> Option<String> {
    let (algo, hex) = d.trim().split_once(':')?;
    let hex = hex.trim().to_ascii_lowercase();
    (algo.eq_ignore_ascii_case("sha256") && hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then_some(hex)
}

// MARK: - Мережа (і file:// для перевірок)

/// file:///C:/x.json, file:///tmp/x.json або просто шлях → шлях; http(s) — None.
fn local_path(url: &str) -> Option<PathBuf> {
    let Some(rest) = url.strip_prefix("file://") else {
        return (!url.contains("://")).then(|| PathBuf::from(url));
    };
    let rest = rest.strip_prefix("localhost").unwrap_or(rest).replace("%20", " ");
    // file:///C:/… — без косої риски перед диском
    let b = rest.as_bytes();
    if b.len() > 2 && b[0] == b'/' && b[2] == b':' && b[1].is_ascii_alphabetic() {
        return Some(PathBuf::from(&rest[1..]));
    }
    Some(PathBuf::from(rest))
}

/// GET через спільного агента (системний TLS). `whole` — ліміт на весь запит (None — без нього, але не більше 30 с
/// тиші між шматками). Не 2xx — помилка з кодом.
fn http_get(url: &str, whole: Option<Duration>) -> Result<ureq::http::Response<ureq::Body>, String> {
    let r = crate::aai::agent()
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .config()
        .timeout_global(whole)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .build()
        .call()
        .map_err(|e| format!("немає зв'язку: {e}"))?;
    let code = r.status().as_u16();
    match code {
        200..=299 => Ok(r),
        403 | 429 => Err(format!("GitHub обмежив запити (HTTP {code})")),
        _ => Err(format!("HTTP {code}")),
    }
}

/// Останній випуск за адресою (GitHub чи VOICE_UPDATE_URL).
pub fn latest(url: &str) -> Result<Release, String> {
    let data = match local_path(url) {
        Some(p) => std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?,
        None => http_get(url, Some(Duration::from_secs(20)))?
            .body_mut()
            .read_to_vec()
            .map_err(|e| format!("немає зв'язку: {e}"))?,
    };
    parse_release(&data, ASSET_NAME)
}

/// Чи є новіша за `current`: Ok(Some) — є, Ok(None) — це найновіша.
pub fn check(url: &str, current: &str) -> Result<Option<Release>, String> {
    let r = latest(url)?;
    Ok(is_newer(&r.version, current).then_some(r))
}

/// Куди класти встановлювач: %TEMP%\Voice-Windows-Setup-<версія>.exe.
pub fn installer_path(version: &str) -> PathBuf {
    std::env::temp_dir().join(format!("Voice-Windows-Setup-{version}.exe"))
}

/// Завантажити файл випуску в `dest`, рахуючи SHA-256 дорогою. `progress(отримано, усього)` — після кожного шматка.
/// Розмір не той чи SHA-256 не збігся — помилка, а файл видаляється.
pub fn download(asset: &Asset, dest: &Path, progress: &mut dyn FnMut(u64, u64)) -> Result<(), String> {
    let r = download_to(asset, dest, progress);
    if r.is_err() {
        let _ = std::fs::remove_file(dest);
    }
    r
}

fn download_to(asset: &Asset, dest: &Path, progress: &mut dyn FnMut(u64, u64)) -> Result<(), String> {
    let mut src: Box<dyn Read> = match local_path(&asset.url) {
        Some(p) => Box::new(std::fs::File::open(&p).map_err(|e| format!("{}: {e}", p.display()))?),
        None => {
            // великий файл: без загального ліміту часу
            Box::new(http_get(&asset.url, None)?.into_body().into_reader())
        }
    };
    let mut out = std::fs::File::create(dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut done = 0u64;
    progress(0, asset.size);
    loop {
        let n = src.read(&mut buf).map_err(|e| format!("обірвалось: {e}"))?;
        if n == 0 {
            break;
        }
        done += n as u64;
        if done > asset.size {
            return Err(format!("файл більший, ніж має бути ({} Б)", asset.size));
        }
        out.write_all(&buf[..n]).map_err(|e| format!("не записується: {e}"))?;
        hash.update(&buf[..n]);
        progress(done, asset.size);
    }
    out.flush().and_then(|_| out.sync_all()).map_err(|e| format!("не записується: {e}"))?;
    if done != asset.size {
        return Err(format!("отримано {done} Б із {}", asset.size));
    }
    if let Some(want) = &asset.sha256 {
        let got = hex(&hash.finalize());
        if &got != want {
            return Err(format!("SHA-256 не збігається ({got})"));
        }
    }
    Ok(())
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// SHA-256 байтів шістнадцятково (для перевірок і тестів).
pub fn sha256_hex(data: &[u8]) -> String {
    hex(&Sha256::digest(data))
}

/// Відсотки для показу: 0…100.
pub fn percent(done: u64, total: u64) -> u8 {
    if total == 0 {
        0
    } else {
        ((done.min(total) as f64 / total as f64) * 100.0).floor() as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(is_newer("1.3.0", "1.2.0"));
        assert!(is_newer("v1.10.0", "1.9.9"));
        assert!(is_newer("2", "1.99.99"));
        assert!(!is_newer("1.2.0", "1.2.0"));
        assert!(!is_newer("v1.2", "1.2.0"));
        assert!(!is_newer("1.1.9", "1.2.0"));
        // попередня версія нижча за ту саму без позначки, але вища за попереднє число
        assert!(is_newer("1.3.0", "1.3.0-dev"));
        assert!(!is_newer("1.3.0-dev", "1.3.0"));
        assert!(is_newer("1.3.0-dev", "1.2.9"));
        assert!(is_newer("1.3.0-rc2", "1.3.0-rc1"));
        assert!(!is_newer("1.3.0+abc", "1.3.0"));
        // незрозуміле — не новіше
        assert!(!is_newer("latest", "1.2.0"));
        assert!(!is_newer("1.3.0", "x"));
        assert!(!is_newer("1.2.3.4", "1.0.0"));
        assert_eq!(Version::parse(" V1.2 "), Some(Version { nums: [1, 2, 0], pre: None }));
    }

    #[test]
    fn current_is_a_version() {
        assert!(Version::parse(current_version()).is_some(), "{}", current_version());
        assert!(!current_version().starts_with('v'));
    }

    const SAMPLE: &str = r#"{
        "tag_name": "v1.3.0",
        "html_url": "https://github.com/kaharlykskyi/voice-app/releases/tag/v1.3.0",
        "assets": [
            {"name": "Voice-macOS.dmg", "browser_download_url": "https://example.com/mac.dmg", "size": 5,
             "digest": "sha256:0000000000000000000000000000000000000000000000000000000000000000"},
            {"name": "Voice-Windows-Setup.exe", "browser_download_url": "https://example.com/win.exe", "size": 12345,
             "digest": "sha256:ABCDEF0123456789abcdef0123456789ABCDEF0123456789abcdef0123456789"}
        ]
    }"#;

    #[test]
    fn release_json() {
        let r = parse_release(SAMPLE.as_bytes(), ASSET_NAME).unwrap();
        assert_eq!(r.version, "1.3.0");
        assert_eq!(r.page, "https://github.com/kaharlykskyi/voice-app/releases/tag/v1.3.0");
        assert_eq!(r.asset.url, "https://example.com/win.exe");
        assert_eq!(r.asset.size, 12345);
        assert_eq!(r.asset.sha256.as_deref(), Some("abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789"));
        let mac = parse_release(SAMPLE.as_bytes(), "Voice-macOS.dmg").unwrap();
        assert_eq!(mac.asset.size, 5);
        // без digest (старі випуски) — лише розмір
        let no_digest = SAMPLE.replace("\"digest\": \"sha256:ABCDEF", "\"x\": \"sha256:ABCDEF");
        assert_eq!(parse_release(no_digest.as_bytes(), ASSET_NAME).unwrap().asset.sha256, None);
        // інший алгоритм — теж без SHA-256
        assert_eq!(parse_digest("sha512:abcd"), None);
        assert!(parse_release(SAMPLE.as_bytes(), "Voice-Linux.AppImage").is_err());
        assert!(parse_release(b"{\"message\": \"Not Found\"}", ASSET_NAME).is_err());
        assert!(parse_release(b"<html>", ASSET_NAME).is_err());
        let no_page = SAMPLE.replace("\"html_url\"", "\"x_url\"");
        assert_eq!(parse_release(no_page.as_bytes(), ASSET_NAME).unwrap().page, RELEASES_PAGE);
    }

    #[test]
    fn file_urls() {
        assert_eq!(local_path("file:///tmp/a%20b.json"), Some(PathBuf::from("/tmp/a b.json")));
        assert_eq!(local_path("file:///C:/Temp/x.json"), Some(PathBuf::from("C:/Temp/x.json")));
        assert_eq!(local_path("file://localhost/tmp/x"), Some(PathBuf::from("/tmp/x")));
        assert_eq!(local_path("/tmp/x.json"), Some(PathBuf::from("/tmp/x.json")));
        assert_eq!(local_path("https://api.github.com/x"), None);
        assert_eq!(local_path("http://127.0.0.1:8080/x"), None);
    }

    #[test]
    fn percents() {
        assert_eq!(percent(0, 0), 0);
        assert_eq!(percent(45, 100), 45);
        assert_eq!(percent(999, 1000), 99);
        assert_eq!(percent(1000, 1000), 100);
        assert_eq!(percent(2000, 1000), 100);
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
