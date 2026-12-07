//! Шрифти смужки: звичайний і напівжирний (як `.system(size: 13, weight: .semibold)` на Mac), плюс запасні
//! для знаків, яких бракує (⌘ тощо). Без шейпінгу: смужка пише короткі українські й англійські слова.
//!
//! Шрифти шукаються в системі за списком кандидатів (Windows: Segoe UI; Mac: SF; Linux: DejaVu/Noto),
//! або програма передає свої байти через [`Fonts::from_bytes`]. Якщо нічого не знайшлося, текст просто не
//! малюється, а ширини оцінюються грубо — смужка все одно працює.
use ab_glyph::{Font, FontVec, GlyphId, Outline, PxScale, VariableFont};
use std::sync::{Arc, OnceLock};

/// Насиченість шрифту.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Weight {
    Regular,
    Semibold,
}

/// Один шрифт (одне накреслення) з наперед пораханими мірами в частках кегля.
pub struct Face {
    font: FontVec,
    upem: f32,
    /// висота великої літери, частка кегля
    cap: f32,
    /// додатковий крок після кожного гліфа, частка кегля (SF на 13 pt трохи стискається, як у CoreText)
    tracking: f32,
}

impl Face {
    /// `index` — номер шрифту в .ttc; `weight` — значення осі wght для змінних шрифтів (SF на Mac).
    pub fn from_vec(data: Vec<u8>, index: u32, weight: Option<f32>) -> Option<Face> {
        let mut font = FontVec::try_from_vec_and_index(data, index).ok()?;
        if let Some(w) = weight {
            font.set_variation(b"wght", w);
        }
        // оптичний розмір під 13 pt (SF: «Text», ширший крок), якщо шрифт таке вміє
        font.set_variation(b"opsz", 13.0);
        let upem = font.units_per_em()?;
        let cap = Self::cap_height(&font).unwrap_or(0.7 * upem) / upem;
        Some(Face {
            font,
            upem,
            cap,
            tracking: 0.0,
        })
    }

    fn cap_height(font: &FontVec) -> Option<f32> {
        let id = font.glyph_id('H');
        if id.0 == 0 {
            return None;
        }
        let o: Outline = font.outline(id)?;
        // у ab_glyph bounds.min.y — верх контуру (y угору)
        let h = o.bounds.min.y;
        (h > 0.0).then_some(h)
    }

    /// Трекінг (додатковий крок після кожного гліфа) у частках кегля.
    pub fn with_tracking(mut self, em: f32) -> Face {
        self.tracking = em;
        self
    }

    pub fn font(&self) -> &FontVec {
        &self.font
    }

    /// Масштаб ab_glyph для кегля `px` пікселів (кегль = em, як у CoreText/DirectWrite).
    pub fn px_scale(&self, px: f32) -> PxScale {
        PxScale::from(px * self.font.height_unscaled() / self.upem)
    }

    pub fn units_per_em(&self) -> f32 {
        self.upem
    }

    /// Висота великої літери в частках кегля.
    pub fn cap_height_em(&self) -> f32 {
        self.cap
    }

    fn advance_em(&self, id: GlyphId) -> f32 {
        self.font.h_advance_unscaled(id) / self.upem + self.tracking
    }

    fn kern_em(&self, a: GlyphId, b: GlyphId) -> f32 {
        self.font.kern_unscaled(a, b) / self.upem
    }

    /// Середина контуру гліфа по вертикалі (угору від базової лінії), частка кегля.
    fn mid_em(&self, ch: char) -> Option<f32> {
        let o = self.font.outline(self.font.glyph_id(ch))?;
        Some((o.bounds.min.y + o.bounds.max.y) / 2.0 / self.upem)
    }
}

/// Номер шрифту в [`Fonts`]: 0 — звичайний, 1 — напівжирний, 2… — запасні.
pub type FaceId = u8;

/// Гліф, поставлений у рядок: зсув від початку рядка в частках кегля.
#[derive(Clone, Copy, Debug)]
pub struct PlacedGlyph {
    pub face: FaceId,
    pub id: GlyphId,
    pub x_em: f32,
    /// зсув по вертикалі (униз — додатний), частка кегля
    pub y_em: f32,
}

/// Набір шрифтів смужки.
#[derive(Default)]
pub struct Fonts {
    regular: Option<Face>,
    semibold: Option<Face>,
    fallback: Vec<Face>,
}

/// Кандидат: шлях, номер у .ttc, значення wght для змінних шрифтів, трекінг (частка кегля).
type Candidate = (&'static str, u32, Option<f32>, f32);

/// SF на 13 pt: CoreText стискає рядок приблизно на 0,1 pt на гліф.
const SF_TRACKING: f32 = -0.1 / 13.0;

const REGULAR: &[Candidate] = &[
    ("%WINDIR%\\Fonts\\segoeui.ttf", 0, None, 0.0),
    (
        "/System/Library/Fonts/SFNS.ttf",
        0,
        Some(400.0),
        SF_TRACKING,
    ),
    ("/System/Library/Fonts/Helvetica.ttc", 0, None, 0.0),
    (
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        0,
        None,
        0.0,
    ),
    ("/usr/share/fonts/TTF/DejaVuSans.ttf", 0, None, 0.0),
    ("/usr/share/fonts/noto/NotoSans-Regular.ttf", 0, None, 0.0),
    (
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        0,
        None,
        0.0,
    ),
];

const SEMIBOLD: &[Candidate] = &[
    ("%WINDIR%\\Fonts\\seguisb.ttf", 0, None, 0.0),
    ("%WINDIR%\\Fonts\\segoeuib.ttf", 0, None, 0.0),
    (
        "/System/Library/Fonts/SFNS.ttf",
        0,
        Some(590.0),
        SF_TRACKING,
    ),
    ("/System/Library/Fonts/Helvetica.ttc", 1, None, 0.0),
    (
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        0,
        None,
        0.0,
    ),
    ("/usr/share/fonts/TTF/DejaVuSans-Bold.ttf", 0, None, 0.0),
    ("/usr/share/fonts/noto/NotoSans-SemiBold.ttf", 0, None, 0.0),
    (
        "/usr/share/fonts/truetype/noto/NotoSans-SemiBold.ttf",
        0,
        None,
        0.0,
    ),
];

const SYMBOLS: &[Candidate] = &[
    ("%WINDIR%\\Fonts\\seguisym.ttf", 0, None, 0.0),
    ("%WINDIR%\\Fonts\\arial.ttf", 0, None, 0.0),
    ("/System/Library/Fonts/Apple Symbols.ttf", 0, None, 0.0),
    ("/System/Library/Fonts/Menlo.ttc", 0, None, 0.0),
    (
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        0,
        None,
        0.0,
    ),
];

fn expand(path: &str) -> String {
    if let Some(rest) = path.strip_prefix("%WINDIR%") {
        let win = std::env::var("WINDIR")
            .or_else(|_| std::env::var("SystemRoot"))
            .unwrap_or_else(|_| "C:\\Windows".into());
        format!("{win}{rest}")
    } else {
        path.to_string()
    }
}

fn load_first(list: &[Candidate]) -> Option<Face> {
    list.iter().find_map(|&(path, index, weight, tracking)| {
        let data = std::fs::read(expand(path)).ok()?;
        Some(Face::from_vec(data, index, weight)?.with_tracking(tracking))
    })
}

/// Помилка: байти не схожі на шрифт TrueType/OpenType.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidFont;

impl std::fmt::Display for InvalidFont {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("invalid font data")
    }
}

impl std::error::Error for InvalidFont {}

impl Fonts {
    /// Без шрифтів: текст не малюється, ширини оцінюються.
    pub fn empty() -> Fonts {
        Fonts::default()
    }

    /// Шрифти системи за списком кандидатів (див. початок модуля).
    pub fn system() -> Fonts {
        let regular = load_first(REGULAR);
        let semibold = load_first(SEMIBOLD);
        let fallback = load_first(SYMBOLS).into_iter().collect();
        Fonts {
            regular,
            semibold,
            fallback,
        }
    }

    /// Спільний набір системних шрифтів (вантажиться раз на програму).
    pub fn shared() -> Arc<Fonts> {
        static SHARED: OnceLock<Arc<Fonts>> = OnceLock::new();
        SHARED.get_or_init(|| Arc::new(Fonts::system())).clone()
    }

    /// Свої шрифти: звичайний і (як є) напівжирний; для змінних шрифтів — значення осі wght.
    /// Якщо напівжирного нема, ним буде звичайний.
    pub fn from_bytes(regular: Vec<u8>, semibold: Option<Vec<u8>>) -> Result<Fonts, InvalidFont> {
        let reg = Face::from_vec(regular, 0, Some(400.0)).ok_or(InvalidFont)?;
        let sb = match semibold {
            Some(d) => Some(Face::from_vec(d, 0, Some(600.0)).ok_or(InvalidFont)?),
            None => None,
        };
        Ok(Fonts {
            regular: Some(reg),
            semibold: sb,
            fallback: Vec::new(),
        })
    }

    /// Те саме, але з готових [`Face`] (наприклад, .ttc з потрібним номером або змінний шрифт з іншою вагою).
    pub fn from_faces(regular: Option<Face>, semibold: Option<Face>) -> Fonts {
        Fonts {
            regular,
            semibold,
            fallback: Vec::new(),
        }
    }

    /// Додає готовий запасний шрифт.
    pub fn push_fallback(&mut self, face: Face) {
        self.fallback.push(face);
    }

    /// Додає запасний шрифт для знаків, яких нема в основних (⌘, стрілки…).
    pub fn with_fallback(mut self, data: Vec<u8>) -> Result<Fonts, InvalidFont> {
        self.fallback
            .push(Face::from_vec(data, 0, None).ok_or(InvalidFont)?);
        Ok(self)
    }

    /// Чи є чим писати.
    pub fn has_text(&self) -> bool {
        self.regular.is_some() || self.semibold.is_some()
    }

    fn main_id(&self, weight: Weight) -> Option<FaceId> {
        match weight {
            Weight::Regular if self.regular.is_some() => Some(0),
            Weight::Semibold if self.semibold.is_some() => Some(1),
            _ if self.regular.is_some() => Some(0),
            _ if self.semibold.is_some() => Some(1),
            _ => None,
        }
    }

    pub fn face(&self, id: FaceId) -> Option<&Face> {
        match id {
            0 => self.regular.as_ref(),
            1 => self.semibold.as_ref(),
            n => self.fallback.get(n as usize - 2),
        }
    }

    /// Основний шрифт для насиченості (або будь-який наявний).
    pub fn main_face(&self, weight: Weight) -> Option<&Face> {
        self.main_id(weight).and_then(|id| self.face(id))
    }

    /// Розставляє гліфи рядка. `tabular` — цифри однакової ширини (як `.monospacedDigit()`).
    /// Повертає гліфи й ширину рядка в частках кегля.
    pub fn layout(
        &self,
        s: &str,
        weight: Weight,
        tabular: bool,
        out: &mut Vec<PlacedGlyph>,
    ) -> f32 {
        out.clear();
        let Some(main) = self.main_id(weight) else {
            return s.chars().count() as f32 * 0.55;
        };
        let main_face = self.face(main).expect("main face");
        let digit_cell = if tabular {
            ('0'..='9')
                .map(|c| main_face.advance_em(main_face.font.glyph_id(c)))
                .fold(0.0, f32::max)
        } else {
            0.0
        };
        // у часі двокрапка — посередині цифр (як контекстна двокрапка SF у CoreText)
        let colon_dy = match (tabular, main_face.mid_em('0'), main_face.mid_em(':')) {
            (true, Some(d), Some(c)) => c - d,
            _ => 0.0,
        };
        let mut x = 0.0;
        let mut prev: Option<(FaceId, GlyphId)> = None;
        for ch in s.chars() {
            let (face_id, id) = self.glyph_for(main, ch);
            let face = self.face(face_id).expect("face");
            if let Some((pf, pid)) = prev {
                if pf == face_id {
                    x += face.kern_em(pid, id);
                }
            }
            let adv = face.advance_em(id);
            if tabular && ch.is_ascii_digit() && face_id == main {
                out.push(PlacedGlyph {
                    face: face_id,
                    id,
                    x_em: x + (digit_cell - adv) / 2.0,
                    y_em: 0.0,
                });
                x += digit_cell;
                prev = None;
            } else {
                let y_em = if ch == ':' && face_id == main {
                    colon_dy
                } else {
                    0.0
                };
                out.push(PlacedGlyph {
                    face: face_id,
                    id,
                    x_em: x,
                    y_em,
                });
                x += adv;
                prev = Some((face_id, id));
            }
        }
        x
    }

    fn glyph_for(&self, main: FaceId, ch: char) -> (FaceId, GlyphId) {
        let face = self.face(main).expect("main face");
        let id = face.font.glyph_id(ch);
        if id.0 != 0 || ch.is_whitespace() {
            return (main, id);
        }
        // інша насиченість, потім запасні
        let other = if main == 0 { 1 } else { 0 };
        if let Some(f) = self.face(other) {
            let id = f.font.glyph_id(ch);
            if id.0 != 0 {
                return (other, id);
            }
        }
        for (i, f) in self.fallback.iter().enumerate() {
            let id = f.font.glyph_id(ch);
            if id.0 != 0 {
                return (i as FaceId + 2, id);
            }
        }
        (main, id)
    }

    /// Ширина рядка в пунктах для кегля `size` (як `NSString.size(withAttributes:)`).
    pub fn text_width(&self, s: &str, weight: Weight, size: f32) -> f32 {
        let mut tmp = Vec::new();
        self.layout(s, weight, false, &mut tmp) * size
    }

    /// Висота великої літери основного шрифту, частка кегля.
    pub fn cap_height(&self, weight: Weight) -> f32 {
        self.main_face(weight).map_or(0.7, |f| f.cap)
    }
}
