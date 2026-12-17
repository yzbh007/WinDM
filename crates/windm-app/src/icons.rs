use egui::{Align2, Color32, FontFamily, FontId, Rect, Response, Sense, Ui, Vec2, vec2};
use lucide_icons::Icon as LucideIcon;

use crate::i18n::LUCIDE_FONT_FAMILY;

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Menu,
    Zap,
    Plus,
    Search,
    Sun,
    Moon,
    ArrowDownCircle,
    CheckCircle,
    Settings,
    ChevronRight,
    Pause,
    Play,
    Refresh,
    Eraser,
    PanelBottom,
    PanelLeft,
    GripVertical,
    ArrowUpToLine,
    X,
    Trash,
    FolderOpen,
    ArrowUpCircle,
    AlertTriangle,
    Inbox,
    DownloadCloud,
    FolderCog,
    Gauge,
    GlobeLock,
    Cpu,
}

impl Icon {
    const fn to_lucide(self) -> LucideIcon {
        match self {
            Self::Menu => LucideIcon::Menu,
            Self::Zap => LucideIcon::Zap,
            Self::Plus => LucideIcon::Plus,
            Self::Search => LucideIcon::Search,
            Self::Sun => LucideIcon::Sun,
            Self::Moon => LucideIcon::Moon,
            Self::ArrowDownCircle => LucideIcon::CircleArrowDown,
            Self::CheckCircle => LucideIcon::CircleCheck,
            Self::Settings => LucideIcon::Settings,
            Self::ChevronRight => LucideIcon::ChevronRight,
            Self::Pause => LucideIcon::Pause,
            Self::Play => LucideIcon::Play,
            Self::Refresh => LucideIcon::RefreshCw,
            Self::Eraser => LucideIcon::Eraser,
            Self::PanelBottom => LucideIcon::PanelBottom,
            Self::PanelLeft => LucideIcon::PanelLeft,
            Self::GripVertical => LucideIcon::GripVertical,
            Self::ArrowUpToLine => LucideIcon::ArrowUpToLine,
            Self::X => LucideIcon::X,
            Self::Trash => LucideIcon::Trash2,
            Self::FolderOpen => LucideIcon::FolderOpen,
            Self::ArrowUpCircle => LucideIcon::CircleArrowUp,
            Self::AlertTriangle => LucideIcon::TriangleAlert,
            Self::Inbox => LucideIcon::Inbox,
            Self::DownloadCloud => LucideIcon::CloudDownload,
            Self::FolderCog => LucideIcon::FolderCog,
            Self::Gauge => LucideIcon::Gauge,
            Self::GlobeLock => LucideIcon::GlobeLock,
            Self::Cpu => LucideIcon::Cpu,
        }
    }
}

/// Render an official Lucide icon glyph via the bundled `lucide` icon font.
pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let size = rect.width().min(rect.height()).max(8.0);
    let glyph = char::from(icon.to_lucide());
    let font_id = FontId::new(size, FontFamily::Name(LUCIDE_FONT_FAMILY.into()));
    painter.text(rect.center(), Align2::CENTER_CENTER, glyph, font_id, color);
}

/// Interactive square icon button with hover background highlight and tooltip.
pub fn icon_button(
    ui: &mut Ui,
    icon: Icon,
    size: Vec2,
    icon_color: Color32,
    hover_color: Color32,
    bg_normal: Color32,
    bg_hover: Color32,
    tooltip: &str,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let fill = if hovered { bg_hover } else { bg_normal };
        if fill != Color32::TRANSPARENT {
            ui.painter().rect_filled(rect, 7.0, fill);
        }
        let icon_side = (size.x.min(size.y) * 0.52).clamp(14.0, 26.0);
        let icon_rect = Rect::from_center_size(rect.center(), vec2(icon_side, icon_side));
        paint_icon(
            ui.painter(),
            icon_rect,
            icon,
            if hovered { hover_color } else { icon_color },
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip)
}
