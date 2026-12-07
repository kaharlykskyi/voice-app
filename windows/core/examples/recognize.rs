//! Перевірка розпізнавання на справжньому записі (той самий код, що в програмі):
//!   cargo run -p voice-core --example recognize -- <file.wav> [live|whole|file] [uk|en|ru]
//! live — як під час диктовки: звук іде шматками по 20 мс у реальному часі; whole — Dictation цілим файлом
//! (обидва — лише російська й англійська); file — upload → transcript (так розпізнається українська; мова — останній аргумент). Ключ — перший з keys.txt (або VOICE_KEYS_FILE).
use voice_core::{aai, dictation, keys, time::mono_now, wav};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let path = args.get(1).expect("треба: recognize <file.wav> [live|whole|file]");
    let mode = args.get(2).map(String::as_str).unwrap_or("live");
    let lang = args.get(3).map(String::as_str).unwrap_or("uk");
    let data = std::fs::read(path).expect("не можу прочитати файл");
    let keys: Vec<String> = match std::env::var("VOICE_KEYS_FILE") {
        Ok(f) => std::fs::read_to_string(f).unwrap().lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect(),
        Err(_) => keys::load_keys(),
    };
    let key = keys.first().expect("немає ключа").clone();
    let secs = wav::wav_seconds(&data).unwrap_or(0.0);
    eprintln!("файл: {secs:.1} с, ключ …{}", keys::key_tail(&key));
    match mode {
        "live" => {
            let samples = wav::wav_samples(&data).unwrap();
            let live = dictation::LiveDictation::start(&key, lang);
            let step = 16000 / 50;
            for c in samples.chunks(step) {
                let bytes: Vec<u8> = c.iter().flat_map(|s| s.to_le_bytes()).collect();
                live.feed(&bytes);
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            let t0 = mono_now();
            let r = live.finish(6.0);
            eprintln!("після «стоп»: {} мс", ((mono_now() - t0) * 1000.0) as i64);
            println!("{r:?}");
        }
        "whole" => {
            let t0 = mono_now();
            let r = dictation::dictate(&data, &key, lang, dictation::dictation_deadline(secs));
            eprintln!("{} мс", ((mono_now() - t0) * 1000.0) as i64);
            println!("{r:?}");
        }
        _ => {
            let out = aai::transcribe(&data, &keys, 0, &[], lang, &|s| eprintln!("{s}"));
            println!("text={:?} failure={:?} upload={:?} create={:?} wait={:?} words={}", out.text, out.failure, out.upload_ms, out.create_ms, out.wait_ms, out.words.len());
        }
    }
}
