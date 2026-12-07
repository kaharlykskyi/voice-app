//! Статистика: скільки записано й сказано, скільки витрачено з безкоштовних $50 і на скільки ще вистачить.
//! Балансу AssemblyAI через API не віддає, тож Voice рахує сам за довжиною розпізнаного звуку. Звірили залишок
//! з кабінетом — рахунок іде від того числа. Те саме, що UsageStats у Swift.
use crate::history::{Engine, Entry, FREE_CREDIT_USD};
use crate::settings::CreditCheck;
use crate::time::Stamp;

pub const DAY_COUNT: usize = 14;

#[derive(Clone, Debug)]
pub struct UsageStats {
    /// від початкових $50
    pub spent: f64,
    pub left: f64,
    /// секунд звуку в розпізнаних диктовках
    pub audio: f64,
    pub takes: i64,
    pub words: i64,
    /// секунд звуку по днях; останній — сьогодні
    pub days: [f64; DAY_COUNT],
    pub checked_at: Option<Stamp>,
}

impl UsageStats {
    pub fn new(entries: &[Entry], credit: Option<&CreditCheck>, now: Stamp) -> UsageStats {
        let today = now.date_naive();
        let mut s = UsageStats {
            spent: 0.0,
            left: FREE_CREDIT_USD,
            audio: 0.0,
            takes: 0,
            words: 0,
            days: [0.0; DAY_COUNT],
            checked_at: credit.map(|c| c.at),
        };
        let mut since = 0.0;
        for e in entries {
            s.spent += e.cost();
            if let Some(c) = credit {
                if e.ts >= c.at {
                    since += e.cost();
                }
            }
            if !e.has_text() {
                continue;
            }
            s.takes += 1;
            s.audio += e.audio_s;
            s.words += e.words() as i64;
            let ago = (today - e.ts.date_naive()).num_days();
            if (0..DAY_COUNT as i64).contains(&ago) {
                s.days[DAY_COUNT - 1 - ago as usize] += e.audio_s;
            }
        }
        if let Some(c) = credit {
            s.left = (c.usd - since).max(0.0);
            s.spent = FREE_CREDIT_USD - s.left;
        } else {
            s.left = (FREE_CREDIT_USD - s.spent).max(0.0);
        }
        s
    }

    pub fn left_share(&self) -> f64 {
        self.left / FREE_CREDIT_USD
    }
    /// Слів за хвилину — коли вже є хоч хвилина звуку.
    pub fn pace(&self) -> Option<i64> {
        (self.audio >= 60.0).then(|| (self.words as f64 / (self.audio / 60.0)).round() as i64)
    }
    pub fn hours_left(&self) -> i64 {
        (self.left / Engine::Dictation.price_per_hour()) as i64
    }
}
