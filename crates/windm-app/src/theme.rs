use egui::{Color32, CornerRadius, Stroke, Style, Visuals};
use windm_core::{Protocol, ThemeMode};

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub is_dark: bool,
    pub bg_canvas: Color32,
    pub bg_panel: Color32,
    pub bg_card: Color32,
    pub bg_elevated: Color32,
    pub bg_hover: Color32,
    pub border: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,

    pub sky: Color32,
    pub sky_btn: Color32,
    pub sky_btn_hover: Color32,
    pub teal: Color32,
    pub violet: Color32,
    pub fuchsia: Color32,
    pub emerald: Color32,
    pub amber: Color32,
    pub rose: Color32,
    pub cyan: Color32,
}

impl Palette {
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self {
                is_dark: true,
                bg_canvas: Color32::from_rgb(0x0a, 0x0d, 0x12),
                bg_panel: Color32::from_rgb(0x0f, 0x13, 0x1a),
                bg_card: Color32::from_rgb(0x14, 0x19, 0x23),
                bg_elevated: Color32::from_rgb(0x1a, 0x21, 0x2e),
                bg_hover: Color32::from_rgb(0x24, 0x2e, 0x3f),
                border: Color32::from_rgb(0x1e, 0x29, 0x3b),
                text_primary: Color32::from_rgb(0xf1, 0xf5, 0xf9),
                text_secondary: Color32::from_rgb(0x94, 0xa3, 0xb8),
                text_muted: Color32::from_rgb(0x64, 0x74, 0x8b),

                sky: Color32::from_rgb(0x38, 0xbd, 0xf8),
                sky_btn: Color32::from_rgb(0x02, 0x84, 0xc7),
                sky_btn_hover: Color32::from_rgb(0x0e, 0xa5, 0xe9),
                teal: Color32::from_rgb(0x2d, 0xd4, 0xbf),
                violet: Color32::from_rgb(0xa7, 0x8b, 0xfa),
                fuchsia: Color32::from_rgb(0xe8, 0x79, 0xf9),
                emerald: Color32::from_rgb(0x34, 0xd3, 0x99),
                amber: Color32::from_rgb(0xfb, 0xbf, 0x24),
                rose: Color32::from_rgb(0xfb, 0x71, 0x85),
                cyan: Color32::from_rgb(0x22, 0xd3, 0xee),
            },
            ThemeMode::Light => Self {
                is_dark: false,
                bg_canvas: Color32::from_rgb(0xf1, 0xf5, 0xf9),
                bg_panel: Color32::from_rgb(0xff, 0xff, 0xff),
                bg_card: Color32::from_rgb(0xf8, 0xfa, 0xfc),
                bg_elevated: Color32::from_rgb(0xe2, 0xe8, 0xf0),
                bg_hover: Color32::from_rgb(0xcb, 0xd5, 0xe1),
                border: Color32::from_rgb(0xcb, 0xd5, 0xe1),
                text_primary: Color32::from_rgb(0x0f, 0x17, 0x2a),
                text_secondary: Color32::from_rgb(0x33, 0x41, 0x55),
                text_muted: Color32::from_rgb(0x64, 0x74, 0x8b),

                sky: Color32::from_rgb(0x02, 0x84, 0xc7),
                sky_btn: Color32::from_rgb(0x02, 0x84, 0xc7),
                sky_btn_hover: Color32::from_rgb(0x0e, 0xa5, 0xe9),
                teal: Color32::from_rgb(0x0d, 0x94, 0x88),
                violet: Color32::from_rgb(0x7c, 0x3a, 0xed),
                fuchsia: Color32::from_rgb(0xc0, 0x26, 0xd3),
                emerald: Color32::from_rgb(0x05, 0x96, 0x69),
                amber: Color32::from_rgb(0xd9, 0x77, 0x06),
                rose: Color32::from_rgb(0xe1, 0x1d, 0x48),
                cyan: Color32::from_rgb(0x06, 0xb6, 0xd4),
            },
        }
    }

    pub fn alpha(&self, color: Color32, a: u8) -> Color32 {
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), a)
    }

    pub fn proto_color(&self, proto: Protocol) -> Color32 {
        match proto {
            Protocol::Http => self.sky,
            Protocol::Ftp => self.teal,
            Protocol::Bt => self.violet,
            Protocol::Magnet => self.fuchsia,
        }
    }
}

pub fn apply_theme(ctx: &egui::Context, mode: ThemeMode) -> Palette {
    let p = Palette::for_mode(mode);
    let mut visuals = if p.is_dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    visuals.panel_fill = p.bg_canvas;
    visuals.window_fill = p.bg_panel;
    visuals.extreme_bg_color = p.bg_card;
    visuals.faint_bg_color = if p.is_dark { p.bg_card } else { p.bg_canvas };
    visuals.override_text_color = Some(p.text_primary);
    visuals.selection.bg_fill = p.alpha(p.sky_btn, 72);
    visuals.selection.stroke = Stroke::new(1.0, p.sky);

    visuals.interact_cursor = Some(egui::CursorIcon::PointingHand);

    visuals.widgets.noninteractive.bg_fill = p.bg_panel;
    visuals.widgets.noninteractive.weak_bg_fill = p.bg_card;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(6);
    visuals.widgets.noninteractive.expansion = 0.0;

    visuals.widgets.inactive.bg_fill = p.bg_card;
    visuals.widgets.inactive.weak_bg_fill = p.bg_card;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, p.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);
    visuals.widgets.inactive.expansion = 0.0;

    visuals.widgets.hovered.bg_fill = p.bg_elevated;
    visuals.widgets.hovered.weak_bg_fill = p.bg_elevated;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::TRANSPARENT);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);
    visuals.widgets.hovered.expansion = 0.0;

    visuals.widgets.active.bg_fill = p.bg_hover;
    visuals.widgets.active.weak_bg_fill = p.bg_hover;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, Color32::TRANSPARENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.active.corner_radius = CornerRadius::same(6);
    visuals.widgets.active.expansion = 0.0;

    visuals.window_corner_radius = CornerRadius::same(14);
    visuals.window_stroke = Stroke::new(1.0, p.border);

    let egui_theme = if p.is_dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    ctx.set_theme(if p.is_dark {
        egui::ThemePreference::Dark
    } else {
        egui::ThemePreference::Light
    });

    let mut style: Style = (*ctx.style_of(egui_theme)).clone();
    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.scroll.bar_width = 6.0;
    ctx.set_style_of(egui_theme, style);

    p
}
