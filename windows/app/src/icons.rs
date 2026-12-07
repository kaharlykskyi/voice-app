//! Значки програм, куди диктували (на Windows — з .exe), як текстури egui. Кешуються.
use std::collections::HashMap;
use std::sync::Mutex;

static CACHE: Mutex<Option<HashMap<String, Option<egui::TextureHandle>>>> = Mutex::new(None);

pub fn app_icon(ctx: &egui::Context, bundle: &str) -> Option<egui::TextureId> {
    let mut g = CACHE.lock().ok()?;
    let map = g.get_or_insert_with(HashMap::new);
    if let Some(h) = map.get(bundle) {
        return h.as_ref().map(|h| h.id());
    }
    let h = crate::platform::exe_icon_rgba(bundle).map(|(w, h, px)| {
        let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &px);
        ctx.load_texture(format!("app-icon-{bundle}"), img, egui::TextureOptions::LINEAR)
    });
    let id = h.as_ref().map(|h| h.id());
    map.insert(bundle.to_string(), h);
    id
}
