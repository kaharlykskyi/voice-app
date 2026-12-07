//! Вигляд Voice: ті самі кольори, що в Mac-версії (нейтральний графіт, бурштиновий акцент), і шрифти Windows:
//! Segoe UI для інтерфейсу, Segoe UI Semibold для заголовків, Georgia для тексту диктовок (книжковий шрифт).
use egui::{Color32, FontData, FontDefinitions, FontFamily};
use std::sync::Arc;

/// Колір з частками 0…1, як RGB у Swift.
pub const fn rgb(r: f64, g: f64, b: f64) -> Color32 {
    Color32::from_rgb((r * 255.0 + 0.5) as u8, (g * 255.0 + 0.5) as u8, (b * 255.0 + 0.5) as u8)
}

pub struct Palette;
impl Palette {
    /// #FF9A3C — головний акцент
    pub const AMBER: Color32 = rgb(1.000, 0.604, 0.235);
    /// #E8572A — жар, глибокий кінець
    pub const EMBER: Color32 = rgb(0.910, 0.341, 0.165);
    /// #FFD9A8 — нитка розжарення, найсвітліше
    pub const FILAMENT: Color32 = rgb(1.000, 0.851, 0.659);
    /// #EDEDF0 — текст
    pub const PAPER: Color32 = rgb(0.929, 0.929, 0.941);
    /// #9A9AA2 — другорядний текст
    pub const ASH: Color32 = rgb(0.604, 0.604, 0.635);
    /// #6A6A72 — неактивне
    pub const DIM: Color32 = rgb(0.416, 0.416, 0.447);
    /// #141416 — тло, нейтральний графіт
    pub const SMOKE: Color32 = rgb(0.078, 0.078, 0.086);
    /// #1B1B1E — панель списку
    pub const SMOKE2: Color32 = rgb(0.106, 0.106, 0.118);
    /// #242428 — пульт програвача
    pub const DECK: Color32 = rgb(0.141, 0.141, 0.157);
    /// #FF5D52 — помилка
    pub const SIGNAL: Color32 = rgb(1.000, 0.365, 0.322);
}

/// Колір із прозорістю (як `.opacity(x)` у SwiftUI).
pub fn op(c: Color32, a: f32) -> Color32 {
    let a = a.clamp(0.0, 1.0);
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a * 255.0).round() as u8)
}

pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}
pub fn serif() -> FontFamily {
    FontFamily::Name("serif".into())
}

/// Перший файл, що знайшовся, з переліку.
fn first_font(paths: &[&str]) -> Option<Vec<u8>> {
    paths.iter().find_map(|p| std::fs::read(p).ok())
}

pub fn fonts_dir() -> String {
    std::env::var("WINDIR").map(|w| format!("{w}\\Fonts")).unwrap_or_else(|_| "C:\\Windows\\Fonts".into())
}

/// Шрифти Windows (а для розробки на Mac — схожі системні).
pub fn install_fonts(ctx: &egui::Context) {
    let f = fonts_dir();
    let regular = first_font(&[
        &format!("{f}\\segoeui.ttf"),
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/Library/Fonts/Arial.ttf",
    ]);
    let semibold_data = first_font(&[
        &format!("{f}\\seguisb.ttf"),
        &format!("{f}\\segoeuib.ttf"),
        "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
    ]);
    let serif_data = first_font(&[
        &format!("{f}\\georgia.ttf"),
        &format!("{f}\\cambria.ttc"),
        "/System/Library/Fonts/Supplemental/Georgia.ttf",
    ]);
    let symbols = first_font(&[&format!("{f}\\seguisym.ttf"), "/System/Library/Fonts/Apple Symbols.ttf"]);

    let mut defs = FontDefinitions::default();
    let mut add = |name: &str, data: Option<Vec<u8>>| -> bool {
        match data {
            Some(d) => {
                defs.font_data.insert(name.into(), Arc::new(FontData::from_owned(d)));
                true
            }
            None => false,
        }
    };
    let has_regular = add("ui", regular);
    let has_semibold = add("ui-semibold", semibold_data);
    let has_serif = add("ui-serif", serif_data);
    let has_symbols = add("ui-symbols", symbols);

    let fallback: Vec<String> = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let chain = |first: Option<&str>| -> Vec<String> {
        let mut v: Vec<String> = Vec::new();
        if let Some(n) = first {
            v.push(n.into());
        }
        if has_regular && first != Some("ui") {
            v.push("ui".into());
        }
        if has_symbols {
            v.push("ui-symbols".into());
        }
        v.extend(fallback.iter().cloned());
        v
    };
    let prop = chain(has_regular.then_some("ui"));
    let semi = chain(if has_semibold { Some("ui-semibold") } else { has_regular.then_some("ui") });
    let ser = chain(if has_serif { Some("ui-serif") } else { has_regular.then_some("ui") });
    defs.families.insert(FontFamily::Proportional, prop);
    defs.families.insert(semibold(), semi);
    defs.families.insert(serif(), ser);
    // значки Phosphor (відкриті, MIT): звичайні — запасним шрифтом для всього тексту, заповнені й жирні — окремо
    egui_phosphor::add_to_fonts(&mut defs, egui_phosphor::Variant::Regular);
    egui_phosphor::add_font_bytes_as_family(&mut defs, "phosphor-fill", egui_phosphor::Variant::Fill.font_bytes());
    egui_phosphor::add_font_bytes_as_family(&mut defs, "phosphor-bold", egui_phosphor::Variant::Bold.font_bytes());
    for fam in [semibold(), serif()] {
        if let Some(v) = defs.families.get_mut(&fam) {
            let at = v.len().min(1);
            v.insert(at, "phosphor".into());
        }
    }
    ctx.set_fonts(defs);
}

/// Темна тема egui під палітру Voice.
pub fn install_style(ctx: &egui::Context) {
    ctx.global_style_mut(|s| {
        let v = &mut s.visuals;
        *v = egui::Visuals::dark();
        v.panel_fill = Palette::SMOKE;
        v.window_fill = Palette::SMOKE;
        v.extreme_bg_color = Palette::SMOKE2;
        v.override_text_color = Some(Palette::PAPER);
        v.selection.bg_fill = op(Palette::AMBER, 0.35);
        v.selection.stroke = egui::Stroke::new(1.0, Palette::AMBER);
        v.hyperlink_color = Palette::AMBER;
        v.text_cursor.stroke = egui::Stroke::new(1.5, Palette::AMBER);
        s.spacing.item_spacing = egui::vec2(0.0, 0.0);
        s.interaction.selectable_labels = false;
    });
}
