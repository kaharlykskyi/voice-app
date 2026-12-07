//! Спільні типи програми: стан запису, клавіша, вигляд смужки, набори звуків.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    Idle,
    Recording,
    Transcribing,
}

/// Клавіша, яку треба натиснути двічі. На Mac — Shift/Option; тут — лівий Ctrl, лівий Shift або правий Alt
/// (лівого Alt немає: після нього вставка в деяких програмах не доходила).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TriggerKey {
    pub id: &'static str,
    /// «правий Shift» — у написах
    pub title: &'static str,
    /// «Правий ⇧» — на перемикачі
    pub short_title: &'static str,
    /// «⇧» чи «Alt» — на клавішах-підказках
    pub glyph: &'static str,
}

impl TriggerKey {
    pub const LEFT_CTRL: TriggerKey =
        TriggerKey { id: "lctrl", title: "лівий Ctrl", short_title: "Лівий Ctrl", glyph: "Ctrl" };
    pub const LEFT_SHIFT: TriggerKey =
        TriggerKey { id: "lshift", title: "лівий Shift", short_title: "Лівий Shift", glyph: "Shift" };
    pub const RIGHT_ALT: TriggerKey =
        TriggerKey { id: "ropt", title: "правий Alt", short_title: "Правий Alt", glyph: "Alt" };
    pub const ALL: [TriggerKey; 3] = [Self::LEFT_CTRL, Self::LEFT_SHIFT, Self::RIGHT_ALT];

    /// Невідоме (зокрема старі «opt» і «rshift») — правий Alt, типовий.
    pub fn by_id(id: &str) -> TriggerKey {
        Self::ALL.into_iter().find(|k| k.id == id).unwrap_or(Self::RIGHT_ALT)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarStyle {
    Spectrum,
    Tape,
    Wave,
}

impl BarStyle {
    pub const ALL: [BarStyle; 3] = [BarStyle::Spectrum, BarStyle::Tape, BarStyle::Wave];
    pub fn id(self) -> &'static str {
        match self {
            BarStyle::Spectrum => "spectrum",
            BarStyle::Tape => "tape",
            BarStyle::Wave => "wave",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            BarStyle::Spectrum => "Спектр",
            BarStyle::Tape => "Стрічка",
            BarStyle::Wave => "Хвиля",
        }
    }
    pub fn by_id(id: &str) -> BarStyle {
        Self::ALL.into_iter().find(|s| s.id() == id).unwrap_or(BarStyle::Wave)
    }
}

/// Набір звуків: id як у settings.json, назва й опис — як у вікні «Звуки».
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoundSetInfo {
    pub id: &'static str,
    pub title: &'static str,
    pub note: &'static str,
}

pub const SOUND_SETS: [SoundSetInfo; 10] = [
    SoundSetInfo { id: "warm", title: "Теплі", note: "Електропіаніно, м'яке й кругле." },
    SoundSetInfo { id: "glass", title: "Кришталеві", note: "Скляні дзвіночки, світлі й прозорі." },
    SoundSetInfo { id: "wood", title: "Дерево", note: "Маримба, дерев'яні молоточки." },
    SoundSetInfo { id: "kalimba", title: "Калімба", note: "Металеві язички, казковий «дзень»." },
    SoundSetInfo { id: "drops", title: "Краплі", note: "Краплі води, легкі й сучасні." },
    SoundSetInfo { id: "harp", title: "Струна", note: "Щипок струни, як на арфі." },
    SoundSetInfo { id: "synth", title: "Синтезатор", note: "М'який аналоговий синтезатор." },
    SoundSetInfo { id: "ticks", title: "Тихі клацання", note: "Ледь чутні, майже без звуку." },
    SoundSetInfo { id: "system", title: "Системні Windows", note: "Звуки самої Windows." },
    SoundSetInfo { id: "off", title: "Без звуків", note: "Voice нічого не відтворює." },
];

pub fn sound_set(id: &str) -> SoundSetInfo {
    SOUND_SETS.into_iter().find(|s| s.id == id).unwrap_or(SOUND_SETS[7])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    Start,
    Stop,
    Error,
    Cancel,
}

impl Cue {
    pub const ALL: [Cue; 4] = [Cue::Start, Cue::Stop, Cue::Error, Cue::Cancel];
    pub fn title(self) -> &'static str {
        match self {
            Cue::Start => "Старт",
            Cue::Stop => "Стоп",
            Cue::Error => "Помилка",
            Cue::Cancel => "Скасування",
        }
    }
}

/// Оновлення — так його показують панель, «Налаштування» і меню трею.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum UpdateView {
    /// ще не перевіряли (або перевірка не вдалась — мовчки)
    #[default]
    Unknown,
    Checking,
    /// це найновіша версія
    Latest,
    /// є нова версія (без «v»)
    Available(String),
    /// завантажується: версія, відсотки
    Downloading(String, u8),
    /// завантажено, ставиться (або чекає, поки скінчиться диктовка)
    Installing(String),
    Failed(String),
}

impl UpdateView {
    /// Нова версія, якщо вона є (тоді в панелі блок угорі, а в треї — «Оновити до …»).
    pub fn offered(&self) -> Option<&str> {
        match self {
            UpdateView::Available(v) | UpdateView::Downloading(v, _) | UpdateView::Installing(v) | UpdateView::Failed(v) => Some(v),
            _ => None,
        }
    }

    /// Чи можна почати оновлення (зараз нічого не завантажується й не ставиться).
    pub fn can_start(&self) -> bool {
        matches!(self, UpdateView::Available(_) | UpdateView::Failed(_))
    }
}
