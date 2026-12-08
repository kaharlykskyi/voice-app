//! Мова інтерфейсу: українська (у коді), англійська й російська — з таблиць перекладів.
//! Спільна таблиця shared/i18n/strings.json (та сама, що в Mac-версії) і своя для Windows — shared/i18n/strings-windows.json
//! (доповнює спільну й перекриває її): `{ "<український текст>": { "en": "…", "ru": "…" } }`.
//! Немає перекладу — показується український текст, тож порожньо не буває ніколи.
//!
//! `t("Скасувати")`, `tf("Сьогодні {0}", &[&x])`; множина — `plural(n, "слово", "слова", "слів")`
//! (у таблиці ключ «слово|слова|слів»: en «word|words», ru «слово|слова|слов»). Дати, числа й розміри —
//! теж тут: місяці й дні тижня — маленькими таблицями, числа — з комою чи крапкою залежно від мови.
use chrono::{Datelike, Timelike};
use std::collections::HashMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;
use voice_core::time::Stamp;

/// Спільна таблиця (build.rs кладе її в OUT_DIR; якщо файлу ще немає — `{}`).
const SHARED: &str = include_str!(concat!(env!("OUT_DIR"), "/strings.json"));
/// Переклади лише для Windows (те, чого немає в Mac-версії: Ctrl, Windows, трей…).
const WINDOWS: &str = include_str!("../../../shared/i18n/strings-windows.json");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Lang {
    #[default]
    Uk,
    En,
    Ru,
}

impl Lang {
    pub const ALL: [Lang; 3] = [Lang::Uk, Lang::En, Lang::Ru];

    /// "uk" | "en" | "ru"; невідоме — українська.
    pub fn from_id(id: &str) -> Lang {
        match id {
            "en" => Lang::En,
            "ru" => Lang::Ru,
            _ => Lang::Uk,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Lang::Uk => "uk",
            Lang::En => "en",
            Lang::Ru => "ru",
        }
    }

    /// Назва мови нею самою — так її підписано в перемикачах (не перекладається).
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::Uk => "Українська",
            Lang::En => "English",
            Lang::Ru => "Русский",
        }
    }
}

static LANG: AtomicU8 = AtomicU8::new(0);

/// Поточна мова інтерфейсу.
pub fn lang() -> Lang {
    match LANG.load(Ordering::Relaxed) {
        1 => Lang::En,
        2 => Lang::Ru,
        _ => Lang::Uk,
    }
}

/// Змінити мову інтерфейсу (діє з наступного кадру кожного вікна).
pub fn set_lang(l: Lang) {
    LANG.store(
        match l {
            Lang::Uk => 0,
            Lang::En => 1,
            Lang::Ru => 2,
        },
        Ordering::Relaxed,
    );
}

/// [en, ru] для кожного українського тексту.
type Table = HashMap<String, [Option<String>; 2]>;

fn parse_into(table: &mut Table, json: &str, source: &str) {
    let v: serde_json::Value = match serde_json::from_str(json) {
        Ok(v) => v,
        Err(e) => {
            voice_core::vlog!("переклади {source}: не читаються ({e})");
            return;
        }
    };
    let Some(o) = v.as_object() else { return };
    for (k, item) in o {
        let row = table.entry(k.clone()).or_insert([None, None]);
        for (i, l) in ["en", "ru"].iter().enumerate() {
            if let Some(s) = item.get(l).and_then(|x| x.as_str()).filter(|s| !s.is_empty()) {
                row[i] = Some(s.to_string());
            }
        }
    }
}

fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = Table::new();
        parse_into(&mut t, SHARED, "i18n/strings.json");
        parse_into(&mut t, WINDOWS, "i18n/strings-windows.json");
        t
    })
}

fn column(l: Lang) -> Option<usize> {
    match l {
        Lang::Uk => None,
        Lang::En => Some(0),
        Lang::Ru => Some(1),
    }
}

/// Переклад тексту мовою `l` (немає — сам український текст).
pub fn t_in(l: Lang, s: &str) -> &str {
    let Some(i) = column(l) else { return s };
    table().get(s).and_then(|v| v[i].as_deref()).unwrap_or(s)
}

/// Чи є переклад цього тексту мовою `l` (для перевірок).
pub fn has(l: Lang, s: &str) -> bool {
    column(l).is_none_or(|i| table().get(s).is_some_and(|v| v[i].is_some()))
}

/// Переклад поточною мовою.
pub fn t(s: &str) -> &str {
    t_in(lang(), s)
}

/// Переклад із підстановкою: `{0}`, `{1}`… → значення.
pub fn tf(s: &str, args: &[&dyn Display]) -> String {
    fill(t(s), args)
}

fn fill(template: &str, args: &[&dyn Display]) -> String {
    let mut out = template.to_string();
    for (i, a) in args.iter().enumerate() {
        out = out.replace(&format!("{{{i}}}"), &a.to_string());
    }
    out
}

/// Українське правило: 1 слово, 2–4 слова, 5+ слів (і 11–14 — «багато»). Російське — таке саме.
fn slavic(n: i64) -> usize {
    let (m10, m100) = (n.abs() % 10, n.abs() % 100);
    if m10 == 1 && m100 != 11 {
        0
    } else if (2..=4).contains(&m10) && !(12..=14).contains(&m100) {
        1
    } else {
        2
    }
}

/// Форма слова для числа `n` поточною мовою; аргументи — українські форми (одне, кілька, багато).
pub fn plural(n: i64, one: &str, few: &str, many: &str) -> String {
    plural_in(lang(), n, one, few, many)
}

pub fn plural_in(l: Lang, n: i64, one: &str, few: &str, many: &str) -> String {
    let uk = [one, few, many][slavic(n)];
    let Some(i) = column(l) else { return uk.to_string() };
    let key = format!("{one}|{few}|{many}");
    let Some(v) = table().get(&key).and_then(|v| v[i].as_deref()) else { return uk.to_string() };
    let forms: Vec<&str> = v.split('|').collect();
    let pick = match l {
        Lang::En => usize::from(n != 1),
        _ => slavic(n),
    };
    forms.get(pick).or(forms.last()).map(|s| s.to_string()).unwrap_or_else(|| uk.to_string())
}

// MARK: - Числа

const NBSP: char = '\u{a0}';

/// 19.94 → «19,9» (англійською — «19.9»).
pub fn num1(v: f64) -> String {
    let s = voice_core::text::ua1(v);
    if lang() == Lang::En { s.replace(',', ".") } else { s }
}

/// 1245 → «1 245» (англійською — «1,245»).
pub fn group(n: i64) -> String {
    let s = voice_core::text::group_digits(n);
    if lang() == Lang::En { s.replace(NBSP, ",") } else { s }
}

/// «$49,80» (англійською — «$49.80»).
pub fn usd(v: f64) -> String {
    let s = voice_core::text::usd(v);
    if lang() == Lang::En { s.replace(',', ".") } else { s }
}

/// «5 слів», «1 245 слів» (Done на смужці, факти в історії).
pub fn words(n: i64) -> String {
    format!("{} {}", group(n), plural(n, "слово", "слова", "слів"))
}

/// 45 → «45 с», 754 → «12 хв», 7980 → «2 год 13 хв» — поточною мовою, число не відривається від одиниці.
pub fn spoken(s: f64) -> String {
    let t = s.round().max(0.0) as i64;
    let out = if t < 60 {
        tf("{0} с", &[&t])
    } else if t / 60 < 60 {
        tf("{0} хв", &[&(t / 60)])
    } else if (t / 60) % 60 == 0 {
        tf("{0} год", &[&(t / 3600)])
    } else {
        tf("{0} год {1} хв", &[&(t / 3600), &((t / 60) % 60)])
    };
    out.replace(' ', "\u{a0}")
}

/// «{0} МБ» → «300 МБ» поточною мовою; число не відривається від одиниці.
pub fn unit(template: &str, v: &str) -> String {
    tf(template, &[&v]).replace(' ', "\u{a0}")
}

/// 860 000 → «840 КБ», 124 000 000 → «118 МБ», 1 300 000 000 → «1,2 ГБ» (двійкові одиниці, як Провідник).
pub fn size(bytes: u64) -> String {
    let b = bytes as f64;
    let (kb, mb, gb) = (1024.0, 1024.0 * 1024.0, 1024.0 * 1024.0 * 1024.0);
    if b < mb {
        unit("{0} КБ", &((b / kb).ceil() as u64).to_string())
    } else if b < gb {
        let v = b / mb;
        unit("{0} МБ", &if v < 10.0 { num1(v) } else { (v.round() as u64).to_string() })
    } else {
        unit("{0} ГБ", &num1(b / gb))
    }
}

// MARK: - Дати

const MONTHS_UK: [&str; 12] =
    ["січня", "лютого", "березня", "квітня", "травня", "червня", "липня", "серпня", "вересня", "жовтня", "листопада", "грудня"];
const MONTHS_RU: [&str; 12] =
    ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"];
const MONTHS_EN: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December",
];
const WEEKDAYS_UK: [&str; 7] = ["понеділок", "вівторок", "середа", "четвер", "п'ятниця", "субота", "неділя"];
const WEEKDAYS_RU: [&str; 7] = ["понедельник", "вторник", "среда", "четверг", "пятница", "суббота", "воскресенье"];
const WEEKDAYS_EN: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

/// «3 грудня» / «December 3» / «3 декабря».
pub fn short_day(d: &Stamp) -> String {
    let m = d.month0() as usize;
    match lang() {
        Lang::Uk => format!("{} {}", d.day(), MONTHS_UK[m]),
        Lang::Ru => format!("{} {}", d.day(), MONTHS_RU[m]),
        Lang::En => format!("{} {}", MONTHS_EN[m], d.day()),
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// Перша літера мала («Немає зв'язку» → «немає зв'язку»), решта як є (щоб «Voice» лишилось «Voice»).
pub fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_lowercase().chain(c).collect()).unwrap_or_default()
}

fn is_today(d: &Stamp) -> bool {
    d.date_naive() == voice_core::time::now().date_naive()
}

fn is_yesterday(d: &Stamp) -> bool {
    voice_core::time::now().date_naive().pred_opt() == Some(d.date_naive())
}

/// «Сьогодні», «Вчора», «Середа, 3 грудня».
pub fn day_title(d: &Stamp) -> String {
    if is_today(d) {
        return t("Сьогодні").to_string();
    }
    if is_yesterday(d) {
        return t("Вчора").to_string();
    }
    let w = d.weekday().num_days_from_monday() as usize;
    let day = match lang() {
        Lang::Uk => WEEKDAYS_UK[w],
        Lang::Ru => WEEKDAYS_RU[w],
        Lang::En => WEEKDAYS_EN[w],
    };
    capitalize(&format!("{day}, {}", short_day(d)))
}

/// «14:57».
pub fn hm(d: &Stamp) -> String {
    format!("{:02}:{:02}", d.hour(), d.minute())
}

/// «Сьогодні о 14:57», «Вчора о 09:12», «10 листопада о 12:00».
pub fn when(d: &Stamp) -> String {
    let day = if is_today(d) {
        t("Сьогодні").to_string()
    } else if is_yesterday(d) {
        t("Вчора").to_string()
    } else {
        short_day(d)
    };
    tf("{0} о {1}", &[&day, &hm(d)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plural_rules() {
        assert_eq!(slavic(1), 0);
        assert_eq!(slavic(3), 1);
        assert_eq!(slavic(11), 2);
        assert_eq!(slavic(22), 1);
        assert_eq!(plural_in(Lang::Uk, 21, "слово", "слова", "слів"), "слово");
        assert_eq!(plural_in(Lang::Uk, 5, "слово", "слова", "слів"), "слів");
        // невідома трійка — українська форма
        assert_eq!(plural_in(Lang::En, 5, "кіт", "коти", "котів"), "котів");
    }

    #[test]
    fn fill_args() {
        assert_eq!(fill("{0} з {1}", &[&1, &"двох"]), "1 з двох");
        assert_eq!(lower_first("Перервано: Voice закрився"), "перервано: Voice закрився");
    }

    /// Усе, що показує Windows-версія, має переклад англійською й російською (спільна таблиця + своя).
    #[test]
    fn every_ui_string_is_translated() {
        let missing = crate::i18n::tests_support::missing();
        assert!(missing.is_empty(), "немає перекладу: {missing:#?}");
    }
}

/// Пошук текстів у коді для перевірки перекладів (лише в тестах): усі українські рядки в app/src, крім журналу
/// (`vlog!`, `log`, `log_later`), коментарів, самого i18n.rs і кількох нетекстових (NOT_UI); `plural(n, "a", "b", "c")` — ключ «a|b|c».
#[cfg(test)]
pub mod tests_support {
    use super::*;

    /// Українські рядки, яких не видно в інтерфейсі (лише журнал чи помилки для нього).
    const NOT_UI: &[&str] = &[
        "немає вхідного аудіопристрою",
        "формат мікрофона: {s}",
        "не можу створити файл {p}",
        "мікрофон не стартував: {s}",
        // подробиця збою для журналу (причину показує Failure::reason)
        "невідомо",
    ];

    /// Тексти з i18n.rs і з core, які показує інтерфейс.
    const EXTRA: &[&str] = &[
        "Сьогодні",
        "Вчора",
        "{0} о {1}",
        "{0} с",
        "{0} хв",
        "{0} год",
        "{0} год {1} хв",
        "{0} КБ",
        "{0} МБ",
        "{0} ГБ",
        "слово|слова|слів",
        "Вставлено",
        "Розпізнаю",
        // причини збою (core/src/aai.rs і controller.rs) — зберігаються українською, показуються перекладеними
        "Не налаштовано ключ",
        "Ключі не працюють",
        "Немає зв'язку",
        "Помилка сервера",
        "Не вдалося розпізнати",
        "Сервер не встиг",
        "невідома причина",
        "Перервано: Voice закрився посеред запису",
        "Перервано: Voice закрився посеред розпізнавання",
    ];

    pub fn missing() -> Vec<String> {
        let mut keys: Vec<String> = EXTRA.iter().map(|s| s.to_string()).collect();
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut stack = vec![src];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") && p.file_name().is_some_and(|n| n != "i18n.rs") {
                    let text = std::fs::read_to_string(&p).unwrap_or_default();
                    // тести (наприкінці файлу) — не інтерфейс
                    let code = text.split("#[cfg(test)]").next().unwrap_or("");
                    keys.extend(ui_strings(code));
                }
            }
        }
        keys.sort();
        keys.dedup();
        keys.into_iter().filter(|k| !NOT_UI.contains(&k.as_str()) && (!has(Lang::En, k) || !has(Lang::Ru, k))).collect()
    }

    fn cyrillic(s: &str) -> bool {
        s.chars().any(|c| ('\u{400}'..='\u{4ff}').contains(&c))
    }

    /// Мінімальний лексер Rust: рядки (зі змістом), коментарі, символи, дужки, слова.
    fn ui_strings(src: &str) -> Vec<String> {
        let c: Vec<char> = src.chars().collect();
        let mut out = Vec::new();
        let (mut i, mut depth) = (0usize, 0i32);
        // глибина дужок, усередині якої йде журнал (vlog!) чи множина (plural)
        let mut log_at: Option<i32> = None;
        let mut plural_at: Option<(i32, Vec<String>)> = None;
        let mut last_word = String::new();
        while i < c.len() {
            let ch = c[i];
            if ch == '/' && c.get(i + 1) == Some(&'/') {
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            if ch == '/' && c.get(i + 1) == Some(&'*') {
                i += 2;
                while i + 1 < c.len() && !(c[i] == '*' && c[i + 1] == '/') {
                    i += 1;
                }
                i += 2;
                continue;
            }
            if ch == '\'' {
                // символ ('"', '\'', '\u{a0}') чи час життя ('a)
                if c.get(i + 1) == Some(&'\\') {
                    i += 2;
                    while i < c.len() && c[i] != '\'' {
                        i += 1;
                    }
                    i += 1;
                } else if c.get(i + 2) == Some(&'\'') {
                    i += 3;
                } else {
                    i += 1;
                }
                continue;
            }
            // r"…", r#"…"# (але не сире ім'я r#type)
            let raw = ch == 'r' && !last_word_continues(&c, i) && {
                let mut k = i + 1;
                while c.get(k) == Some(&'#') {
                    k += 1;
                }
                c.get(k) == Some(&'"')
            };
            if ch == '"' || raw {
                let mut hashes = 0;
                if raw {
                    i += 1;
                    while c.get(i) == Some(&'#') {
                        hashes += 1;
                        i += 1;
                    }
                }
                i += 1; // відкривна лапка
                let mut lit = String::new();
                while i < c.len() {
                    if !raw && c[i] == '\\' {
                        match c.get(i + 1) {
                            Some('n') => lit.push('\n'),
                            Some('"') => lit.push('"'),
                            Some('\\') => lit.push('\\'),
                            Some('\'') => lit.push('\''),
                            Some('u') => {
                                let end = (i..c.len()).find(|&k| c[k] == '}').unwrap_or(i + 1);
                                let hex: String = c[i + 3..end].iter().collect();
                                if let Some(x) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                                    lit.push(x);
                                }
                                i = end + 1;
                                continue;
                            }
                            Some('\n') => {
                                // «\» в кінці рядка: перенесення і відступ не входять у текст
                                i += 2;
                                while i < c.len() && c[i].is_whitespace() {
                                    i += 1;
                                }
                                continue;
                            }
                            _ => {}
                        }
                        i += 2;
                        continue;
                    }
                    if c[i] == '"' && (0..hashes).all(|k| c.get(i + 1 + k) == Some(&'#')) {
                        i += 1 + hashes;
                        break;
                    }
                    lit.push(c[i]);
                    i += 1;
                }
                if cyrillic(&lit) && log_at.is_none() {
                    match &mut plural_at {
                        Some((_, forms)) => forms.push(lit),
                        None => out.push(lit),
                    }
                }
                last_word.clear();
                continue;
            }
            if ch.is_alphanumeric() || ch == '_' || ch == '!' {
                last_word.push(ch);
                i += 1;
                continue;
            }
            if ch == '(' {
                if (last_word == "vlog!" || last_word == "log" || last_word == "log_later") && log_at.is_none() {
                    log_at = Some(depth);
                }
                if (last_word == "plural" || last_word == "plural_in") && plural_at.is_none() {
                    plural_at = Some((depth, Vec::new()));
                }
                depth += 1;
            } else if ch == ')' {
                depth -= 1;
                if log_at == Some(depth) {
                    log_at = None;
                }
                if plural_at.as_ref().is_some_and(|(d, _)| *d == depth) {
                    let (_, forms) = plural_at.take().unwrap_or_default();
                    if forms.len() == 3 {
                        out.push(forms.join("|"));
                    } else {
                        out.extend(forms);
                    }
                }
            }
            if !ch.is_whitespace() {
                last_word.clear();
            }
            i += 1;
        }
        out
    }

    /// `r` — частина слова (наприклад, `for"`)? Тоді це не сирий рядок.
    fn last_word_continues(c: &[char], i: usize) -> bool {
        i > 0 && (c[i - 1].is_alphanumeric() || c[i - 1] == '_')
    }

    #[test]
    fn lexer() {
        let src = r##"
            vlog!("журнал {x}", if a { "так" } else { "ні" });
            let a = t("Скасувати"); // "коментар"
            let q = '"'; let l: &'static str = "Обрати";
            let p = plural(n, "слово", "слова", "слів");
            let r = r#"сирий "рядок""#;
            let m = "перший \
                     другий";
            let k = INPUT { r#type: 1 }; let z = "після";
        "##;
        assert_eq!(ui_strings(src), ["Скасувати", "Обрати", "слово|слова|слів", "сирий \"рядок\"", "перший другий", "після"]);
    }
}
