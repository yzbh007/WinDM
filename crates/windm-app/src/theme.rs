use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

use egui::{Color32, CornerRadius, FontFamily, FontId, Stroke, Style, TextStyle, Visuals};
use windm_core::{Protocol, ThemeMode};

static SYSTEM_UI_SCALE: OnceLock<f32> = OnceLock::new();
static ACTIVE_UI_SCALE_BITS: AtomicU32 = AtomicU32::new(0);

/// System text scale factor (from Windows Accessibility `TextScaleFactor`, e.g. 1.4 for 140%).
pub fn system_ui_scale() -> f32 {
    *SYSTEM_UI_SCALE.get_or_init(windm_platform::system_text_scale_factor)
}

/// Active UI scale factor (either user override or Windows Accessibility `TextScaleFactor`).
/// Applied directly to integer pixel font sizes & layout dimensions while keeping `zoom_factor = 1.0`
/// so egui rasterizes crisp pixel-aligned glyphs without blurry fractional canvas scaling.
pub fn ui_scale() -> f32 {
    let bits = ACTIVE_UI_SCALE_BITS.load(Ordering::Relaxed);
    if bits == 0 {
        system_ui_scale()
    } else {
        f32::from_bits(bits)
    }
}

/// Apply user-selected UI scale percentage (`0` = follow system, `80..=200` = manual %).
pub fn set_ui_scale_percent(percent: u16) -> f32 {
    let effective = if percent == 0 {
        system_ui_scale()
    } else {
        (percent as f32 / 100.0).clamp(0.8, 2.0)
    };
    ACTIVE_UI_SCALE_BITS.store(effective.to_bits(), Ordering::Relaxed);
    effective
}

#[inline]
pub fn px(base: f32) -> f32 {
    (base * ui_scale()).round()
}

#[inline]
pub fn px_i8(base: i8) -> i8 {
    ((base as f32) * ui_scale()).round().clamp(0.0, 120.0) as i8
}

/// Paint a crisp pixel-aligned 1px horizontal divider without `epaint` stroke feathering.
#[inline]
pub fn paint_h_divider(painter: &egui::Painter, x_min: f32, x_max: f32, y: f32, color: Color32) {
    let y0 = y.round();
    painter.rect_filled(
        egui::Rect::from_min_max(egui::pos2(x_min.round(), y0), egui::pos2(x_max.round(), y0 + 1.0)),
        0.0,
        color,
    );
}

/// Paint a crisp pixel-aligned 1px vertical divider without `epaint` stroke feathering.
#[inline]
pub fn paint_v_divider(painter: &egui::Painter, x: f32, y_min: f32, y_max: f32, color: Color32) {
    let x0 = x.round();
    painter.rect_filled(
        egui::Rect::from_min_max(egui::pos2(x0, y_min.round()), egui::pos2(x0 + 1.0, y_max.round())),
        0.0,
        color,
    );
}

/// Centralized typography scale (integer pixel sizes scaled by Windows `TextScaleFactor`).
pub mod font_size {
    use super::px;

    #[inline]
    pub fn heading() -> f32 {
        px(18.0)
    }
    #[inline]
    pub fn subheading() -> f32 {
        px(14.5)
    }
    #[inline]
    pub fn body() -> f32 {
        px(13.0)
    }
    #[inline]
    pub fn button() -> f32 {
        px(12.5)
    }
    #[inline]
    pub fn monospace() -> f32 {
        px(12.0)
    }
    #[inline]
    pub fn small() -> f32 {
        px(11.5)
    }
    #[inline]
    pub fn badge() -> f32 {
        px(10.5)
    }
}

/// Shared chrome dimensions so docked panels, overlays, and toasts stay aligned.
pub mod layout {
    use super::px;

    #[inline]
    pub fn topbar_height() -> f32 {
        px(48.0)
    }
    #[inline]
    pub fn sidebar_width() -> f32 {
        px(196.0)
    }
    #[inline]
    pub fn inspector_height() -> f32 {
        px(244.0)
    }
    #[inline]
    pub fn sidebar_breakpoint() -> f32 {
        (1024.0 * super::ui_scale()).clamp(960.0, 1440.0)
    }

    const BASE_DEFAULT_WINDOW_W: f32 = 1280.0;
    const BASE_DEFAULT_WINDOW_H: f32 = 820.0;
    const BASE_MIN_WINDOW_W: f32 = 820.0;
    const BASE_MIN_WINDOW_H: f32 = 580.0;

    /// Convert a work area (already excluding taskbar) to maximum usable window inner size.
    #[inline]
    pub fn max_inner_from_work_area(work_area: [f32; 2]) -> [f32; 2] {
        [(work_area[0] - 16.0).max(360.0), (work_area[1] - 42.0).max(320.0)]
    }

    /// Convert a full monitor size (including taskbar) to maximum usable window inner size.
    #[inline]
    pub fn max_inner_from_monitor(monitor_size: [f32; 2]) -> [f32; 2] {
        [(monitor_size[0] - 16.0).max(360.0), (monitor_size[1] - 88.0).max(320.0)]
    }

    /// Minimum window inner size scaled by `ui_scale()` and clamped to the available screen budget.
    pub fn min_window_size(max_inner: Option<[f32; 2]>) -> [f32; 2] {
        let mut w = px(BASE_MIN_WINDOW_W);
        let mut h = px(BASE_MIN_WINDOW_H);
        if let Some([max_w, max_h]) = max_inner {
            w = w.min((max_w * 0.92).round().max(360.0));
            h = h.min((max_h * 0.92).round().max(320.0));
        }
        [w, h]
    }

    /// Default startup window inner size scaled by `ui_scale()` and clamped to the available screen budget.
    pub fn default_window_size(max_inner: Option<[f32; 2]>) -> [f32; 2] {
        let min_size = min_window_size(max_inner);
        let mut w = px(BASE_DEFAULT_WINDOW_W);
        let mut h = px(BASE_DEFAULT_WINDOW_H);
        if let Some([max_w, max_h]) = max_inner {
            w = w.min(max_w);
            h = h.min(max_h);
        }
        [w.max(min_size[0]), h.max(min_size[1])]
    }
}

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
                text_secondary: Color32::from_rgb(0x1e, 0x29, 0x3b),
                text_muted: Color32::from_rgb(0x47, 0x55, 0x69),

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
    let mut visuals = if p.is_dark { Visuals::dark() } else { Visuals::light() };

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
    style.text_styles = [
        (
            TextStyle::Heading,
            FontId::new(font_size::heading(), FontFamily::Proportional),
        ),
        (
            TextStyle::Body,
            FontId::new(font_size::body(), FontFamily::Proportional),
        ),
        (
            TextStyle::Button,
            FontId::new(font_size::button(), FontFamily::Proportional),
        ),
        (
            TextStyle::Monospace,
            FontId::new(font_size::monospace(), FontFamily::Monospace),
        ),
        (
            TextStyle::Small,
            FontId::new(font_size::small(), FontFamily::Proportional),
        ),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(px(8.0), px(7.0));
    style.spacing.button_padding = egui::vec2(px(11.0), px(5.0));
    style.spacing.interact_size = egui::vec2(px(40.0), px(26.0));
    style.spacing.indent = px(18.0);
    style.spacing.combo_height = px(220.0);
    style.spacing.icon_width = px(14.0);
    style.spacing.icon_width_inner = px(8.0);
    style.spacing.icon_spacing = px(6.0);
    style.spacing.scroll.bar_width = px(6.0).max(6.0);
    ctx.set_style_of(egui_theme, style);

    p
}
