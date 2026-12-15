use egui::{FontData, FontDefinitions, FontFamily};
use std::sync::Arc;
use windm_core::Language;
use windm_platform::load_system_fonts_for_language;

pub fn detect_initial_language() -> Language {
    sys_locale::get_locale()
        .map(|loc| Language::from_system_locale(&loc))
        .unwrap_or(Language::ZhCn)
}

/// Apply locale string to `rust-i18n` and hot-swap Windows system fonts in `egui::Context`
/// so only the active language's CJK font is held in memory.
pub fn apply_language_and_fonts(ctx: &egui::Context, language: Language) {
    rust_i18n::set_locale(language.locale_code());

    let loaded = load_system_fonts_for_language(language);
    let mut fonts = FontDefinitions::default();

    if let Some(prop_bytes) = loaded.proportional_bytes {
        let key = "windm_sys_prop".to_string();
        fonts
            .font_data
            .insert(key.clone(), Arc::new(FontData::from_owned(prop_bytes)));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, key.clone());
        // Also append proportional font as CJK fallback for monospace labels
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .push(key);
    }

    if let Some(mono_bytes) = loaded.monospace_bytes {
        let key = "windm_sys_mono".to_string();
        fonts
            .font_data
            .insert(key.clone(), Arc::new(FontData::from_owned(mono_bytes)));
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, key);
    }

    ctx.set_fonts(fonts);
}
