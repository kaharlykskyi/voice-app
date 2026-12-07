//! Логіка диктовки поверх перевірених портів: чистка тексту, захист від тиші, словник, спектр.
use crate::ported::{dictation, silence, spectrum, vocabulary};

pub use silence::VoiceActivity;

/// Прибирає «э-э» і починає кожне речення з великої (tidyText).
pub fn tidy_text(s: &str) -> String {
    dictation::tidy_text(s.to_string()).unwrap_or_else(|_| s.to_string())
}

/// Скільки чекати Dictation цілим файлом.
pub fn dictation_deadline(audio_s: f64) -> f64 {
    dictation::dictation_deadline(audio_s).unwrap_or(8.0 + audio_s / 10.0)
}

/// Прибрати те, що розпізнавач «почув» у тиші (титри з відео тощо). Повертає текст і скільки слів прибрано.
pub fn clean_hallucinations(text: &str, words: &[crate::aai::Word], vad: Option<&VoiceActivity>) -> (String, usize) {
    let w: Vec<silence::Word> =
        words.iter().map(|x| silence::Word { text: x.text.clone(), start: x.start, end: x.end }).collect();
    silence::clean(text, &w, vad)
}

/// Словник: терміни (підказка AssemblyAI) з тексту dictionary.txt.
pub fn vocabulary_terms(dictionary: &str) -> Vec<String> {
    vocabulary::vocabulary_terms(dictionary.to_string()).unwrap_or_default()
}

/// Словник: заміни цілими словами.
pub fn vocabulary_apply(dictionary: &str, s: &str) -> String {
    vocabulary::vocabulary_apply(dictionary.to_string(), s.to_string()).unwrap_or_else(|_| s.to_string())
}

/// Текст словника з файлу ("" — словника немає).
pub fn dictionary_text() -> String {
    std::fs::read_to_string(crate::paths::vocabulary_path()).unwrap_or_default()
}

const VOCABULARY_TEMPLATE: &str = "# Словник Voice. Правки діють з наступної диктовки.
#
# Термін: один на рядок, так, як його треба писати.
#   Laravel
# Заміна: що пише розпізнавач (через кому), потім «=» і як треба.
#   шел, шела, шеле = Shell
# Регістр не важливий, замінюються лише цілі слова. Рядок із «#» на початку не читається.

";

/// Створити файл словника з поясненням, якщо його ще немає.
pub fn ensure_vocabulary_file() {
    let p = crate::paths::vocabulary_path();
    if !p.exists() {
        crate::paths::ensure_dirs();
        let _ = std::fs::write(p, VOCABULARY_TEMPLATE.replace('\n', "\r\n"));
    }
}

/// Спектр голосу для смужки (20 смуг 0…1) — аналізатор тримає стан між шматками.
pub struct Spectrum(spectrum::SpectrumAnalyzer);

impl Default for Spectrum {
    fn default() -> Self {
        Spectrum(spectrum::SpectrumAnalyzer::new())
    }
}

impl Spectrum {
    pub fn levels(&mut self, chunk: &[i16]) -> Vec<f32> {
        self.0.levels(chunk)
    }
}
