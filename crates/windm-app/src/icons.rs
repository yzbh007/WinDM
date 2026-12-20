use egui::{Align2, Color32, FontFamily, FontId, Rect, Response, Sense, TextureHandle, TextureOptions, Ui, Vec2, vec2};
use lucide_icons::Icon as LucideIcon;

use crate::i18n::LUCIDE_FONT_FAMILY;

const BRAND_ICON_64_PNG: &[u8] = include_bytes!("../assets/windm_64x64.png");
const BRAND_ICON_256_PNG: &[u8] = include_bytes!("../assets/windm_256x256.png");

/// Decode an embedded RGBA PNG into raw pixels and dimensions.
pub fn decode_png_rgba(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().expect("failed to read embedded PNG header");
    let buf_size = reader.output_buffer_size().expect("PNG output buffer size overflow");
    let mut buf = vec![0u8; buf_size];
    let info = reader
        .next_frame(&mut buf)
        .expect("failed to decode embedded PNG frame");
    let raw = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => raw.to_vec(),
        png::ColorType::Rgb => raw
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect(),
        other => panic!("unexpected PNG color type: {other:?}"),
    };
    (info.width, info.height, rgba)
}

/// Build the high-resolution window / taskbar icon from the embedded 256×256 PNG.
pub fn build_app_icon() -> egui::IconData {
    let (width, height, rgba) = decode_png_rgba(BRAND_ICON_256_PNG);
    egui::IconData { rgba, width, height }
}

/// Paint the WinDM brand icon texture inside `rect`, caching the GPU texture in egui context data.
pub fn paint_brand_icon(ui: &Ui, rect: Rect) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let ctx = ui.ctx();
    let tex_id = egui::Id::unique("windm_brand_icon_tex");
    let handle = ctx.data(|d| d.get_temp::<TextureHandle>(tex_id)).unwrap_or_else(|| {
        let (w, h, rgba) = decode_png_rgba(BRAND_ICON_64_PNG);
        let image = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
        let tex = ctx.load_texture("windm_brand_icon", image, TextureOptions::LINEAR);
        ctx.data_mut(|d| d.insert_temp(tex_id, tex.clone()));
        tex
    });
    let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    ui.painter().image(handle.id(), rect, uv, Color32::WHITE);
}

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
    Copy,
    Check,
    Save,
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
            Self::Copy => LucideIcon::Copy,
            Self::Check => LucideIcon::Check,
            Self::Save => LucideIcon::Save,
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
#[allow(clippy::too_many_arguments)]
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
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if tooltip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tooltip)
    }
}

/// Paint a crisp vector country flag inside `rect` (recommended aspect ~3:2, e.g. 18x12),
/// falling back to a clean ISO-code badge for less common regions.
pub fn paint_country_flag(painter: &egui::Painter, rect: Rect, iso_code: &str, border_color: Color32) {
    let code = iso_code.trim().to_ascii_uppercase();
    let r = rect;
    let w = r.width();
    let h = r.height();

    let red = Color32::from_rgb(0xdc, 0x26, 0x26);
    let dark_red = Color32::from_rgb(0xb9, 0x1c, 0x1c);
    let blue = Color32::from_rgb(0x1d, 0x4e, 0xd8);
    let navy = Color32::from_rgb(0x1e, 0x3a, 0x8a);
    let sky = Color32::from_rgb(0x02, 0x84, 0xc7);
    let yellow = Color32::from_rgb(0xfa, 0xcc, 0x15);
    let gold = Color32::from_rgb(0xea, 0xb3, 0x08);
    let green = Color32::from_rgb(0x16, 0xa3, 0x4a);
    let orange = Color32::from_rgb(0xea, 0x58, 0x0c);
    let black = Color32::from_rgb(0x18, 0x18, 0x1b);
    let white = Color32::WHITE;

    match code.as_str() {
        "CN" => {
            painter.rect_filled(r, 2.0, red);
            painter.circle_filled(egui::pos2(r.left() + w * 0.25, r.top() + h * 0.34), h * 0.17, yellow);
            for (dx, dy) in [(0.42, 0.18), (0.48, 0.30), (0.46, 0.44), (0.38, 0.54)] {
                painter.circle_filled(egui::pos2(r.left() + w * dx, r.top() + h * dy), h * 0.06, yellow);
            }
        }
        "US" => {
            painter.rect_filled(r, 2.0, white);
            let stripe_h = h / 7.0;
            for i in (0..7).step_by(2) {
                let sy = r.top() + i as f32 * stripe_h;
                painter.rect_filled(
                    Rect::from_min_max(
                        egui::pos2(r.left(), sy),
                        egui::pos2(r.right(), (sy + stripe_h).min(r.bottom())),
                    ),
                    0.0,
                    red,
                );
            }
            painter.rect_filled(
                Rect::from_min_max(r.min, egui::pos2(r.left() + w * 0.46, r.top() + h * 0.57)),
                0.0,
                navy,
            );
            for row in 0..2 {
                for col in 0..3 {
                    painter.circle_filled(
                        egui::pos2(
                            r.left() + w * (0.10 + col as f32 * 0.13),
                            r.top() + h * (0.18 + row as f32 * 0.22),
                        ),
                        (h * 0.045).max(0.8),
                        white,
                    );
                }
            }
        }
        "JP" => {
            painter.rect_filled(r, 2.0, white);
            painter.circle_filled(r.center(), h * 0.28, dark_red);
        }
        "KR" => {
            painter.rect_filled(r, 2.0, white);
            let rad = h * 0.24;
            painter.circle_filled(r.center() - vec2(0.0, rad * 0.25), rad, red);
            painter.circle_filled(r.center() + vec2(0.0, rad * 0.25), rad, blue);
            painter.circle_filled(r.center() - vec2(0.0, rad * 0.25), rad * 0.72, red);
            for (dx, dy) in [(-0.30, -0.26), (0.30, -0.26), (-0.30, 0.26), (0.30, 0.26)] {
                painter.circle_filled(
                    egui::pos2(r.center().x + w * dx, r.center().y + h * dy),
                    h * 0.06,
                    black,
                );
            }
        }
        "DE" => h_tricolor(painter, r, black, red, gold),
        "NL" => h_tricolor(painter, r, dark_red, white, blue),
        "RU" => h_tricolor(painter, r, white, blue, red),
        "AT" => h_tricolor(painter, r, red, white, red),
        "IN" => {
            h_tricolor(painter, r, orange, white, green);
            painter.circle_stroke(r.center(), h * 0.13, egui::Stroke::new(1.0, navy));
        }
        "FR" => v_tricolor(painter, r, blue, white, red),
        "IT" => v_tricolor(painter, r, green, white, red),
        "IE" => v_tricolor(painter, r, green, white, orange),
        "BE" => v_tricolor(painter, r, black, yellow, red),
        "PL" => h_bicolor(painter, r, white, red),
        "UA" => h_bicolor(painter, r, sky, yellow),
        "SG" => {
            h_bicolor(painter, r, red, white);
            painter.circle_filled(egui::pos2(r.left() + w * 0.22, r.top() + h * 0.25), h * 0.14, white);
            painter.circle_filled(egui::pos2(r.left() + w * 0.26, r.top() + h * 0.25), h * 0.12, red);
        }
        "GB" => {
            painter.rect_filled(r, 2.0, navy);
            painter.line_segment([r.left_top(), r.right_bottom()], egui::Stroke::new(2.2, white));
            painter.line_segment([r.right_top(), r.left_bottom()], egui::Stroke::new(2.2, white));
            painter.line_segment([r.left_top(), r.right_bottom()], egui::Stroke::new(1.0, red));
            painter.line_segment([r.right_top(), r.left_bottom()], egui::Stroke::new(1.0, red));
            painter.line_segment(
                [egui::pos2(r.center().x, r.top()), egui::pos2(r.center().x, r.bottom())],
                egui::Stroke::new(3.0, white),
            );
            painter.line_segment(
                [egui::pos2(r.left(), r.center().y), egui::pos2(r.right(), r.center().y)],
                egui::Stroke::new(3.0, white),
            );
            painter.line_segment(
                [egui::pos2(r.center().x, r.top()), egui::pos2(r.center().x, r.bottom())],
                egui::Stroke::new(1.6, red),
            );
            painter.line_segment(
                [egui::pos2(r.left(), r.center().y), egui::pos2(r.right(), r.center().y)],
                egui::Stroke::new(1.6, red),
            );
        }
        "SE" => nordic_cross(painter, r, blue, yellow),
        "FI" => nordic_cross(painter, r, white, blue),
        "NO" => nordic_cross(painter, r, red, white),
        "DK" => nordic_cross(painter, r, red, white),
        "CH" => {
            painter.rect_filled(r, 2.0, red);
            let t = (h * 0.20).max(2.0);
            painter.line_segment(
                [
                    egui::pos2(r.center().x, r.top() + h * 0.22),
                    egui::pos2(r.center().x, r.bottom() - h * 0.22),
                ],
                egui::Stroke::new(t, white),
            );
            painter.line_segment(
                [
                    egui::pos2(r.center().x - h * 0.28, r.center().y),
                    egui::pos2(r.center().x + h * 0.28, r.center().y),
                ],
                egui::Stroke::new(t, white),
            );
        }
        "CA" => {
            v_tricolor(painter, r, red, white, red);
            painter.circle_filled(r.center(), h * 0.17, red);
        }
        "AU" => {
            painter.rect_filled(r, 2.0, navy);
            painter.rect_filled(
                Rect::from_min_max(r.min, egui::pos2(r.left() + w * 0.45, r.top() + h * 0.50)),
                0.0,
                blue,
            );
            painter.line_segment(
                [
                    egui::pos2(r.left() + w * 0.225, r.top()),
                    egui::pos2(r.left() + w * 0.225, r.top() + h * 0.50),
                ],
                egui::Stroke::new(1.4, red),
            );
            painter.line_segment(
                [
                    egui::pos2(r.left(), r.top() + h * 0.25),
                    egui::pos2(r.left() + w * 0.45, r.top() + h * 0.25),
                ],
                egui::Stroke::new(1.4, red),
            );
            painter.circle_filled(egui::pos2(r.left() + w * 0.72, r.top() + h * 0.35), h * 0.08, white);
            painter.circle_filled(egui::pos2(r.left() + w * 0.78, r.top() + h * 0.68), h * 0.08, white);
        }
        "BR" => {
            painter.rect_filled(r, 2.0, green);
            painter.add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(r.center().x, r.top() + h * 0.15),
                    egui::pos2(r.right() - w * 0.15, r.center().y),
                    egui::pos2(r.center().x, r.bottom() - h * 0.15),
                    egui::pos2(r.left() + w * 0.15, r.center().y),
                ],
                yellow,
                egui::Stroke::NONE,
            ));
            painter.circle_filled(r.center(), h * 0.18, navy);
        }
        "HK" => {
            painter.rect_filled(r, 2.0, red);
            painter.circle_filled(r.center(), h * 0.22, white);
        }
        "TW" => {
            painter.rect_filled(r, 2.0, red);
            painter.rect_filled(
                Rect::from_min_max(r.min, egui::pos2(r.left() + w * 0.48, r.top() + h * 0.52)),
                0.0,
                navy,
            );
            painter.circle_filled(egui::pos2(r.left() + w * 0.24, r.top() + h * 0.26), h * 0.15, white);
        }
        _ => {
            painter.rect_filled(r, 2.0, sky);
            let label = if code.is_empty() { "--" } else { &code };
            painter.text(
                r.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::monospace((h * 0.62).max(8.0)),
                white,
            );
        }
    }

    painter.rect_stroke(r, 2.0, egui::Stroke::new(0.8, border_color), egui::StrokeKind::Inside);
}

fn h_tricolor(painter: &egui::Painter, r: Rect, c1: Color32, c2: Color32, c3: Color32) {
    let h3 = r.height() / 3.0;
    painter.rect_filled(Rect::from_min_max(r.min, egui::pos2(r.right(), r.top() + h3)), 0.0, c1);
    painter.rect_filled(
        Rect::from_min_max(
            egui::pos2(r.left(), r.top() + h3),
            egui::pos2(r.right(), r.top() + h3 * 2.0),
        ),
        0.0,
        c2,
    );
    painter.rect_filled(
        Rect::from_min_max(egui::pos2(r.left(), r.top() + h3 * 2.0), r.max),
        0.0,
        c3,
    );
}

fn v_tricolor(painter: &egui::Painter, r: Rect, c1: Color32, c2: Color32, c3: Color32) {
    let w3 = r.width() / 3.0;
    painter.rect_filled(
        Rect::from_min_max(r.min, egui::pos2(r.left() + w3, r.bottom())),
        0.0,
        c1,
    );
    painter.rect_filled(
        Rect::from_min_max(
            egui::pos2(r.left() + w3, r.top()),
            egui::pos2(r.left() + w3 * 2.0, r.bottom()),
        ),
        0.0,
        c2,
    );
    painter.rect_filled(
        Rect::from_min_max(egui::pos2(r.left() + w3 * 2.0, r.top()), r.max),
        0.0,
        c3,
    );
}

fn h_bicolor(painter: &egui::Painter, r: Rect, c1: Color32, c2: Color32) {
    let mid = r.center().y;
    painter.rect_filled(Rect::from_min_max(r.min, egui::pos2(r.right(), mid)), 0.0, c1);
    painter.rect_filled(Rect::from_min_max(egui::pos2(r.left(), mid), r.max), 0.0, c2);
}

fn nordic_cross(painter: &egui::Painter, r: Rect, bg: Color32, cross: Color32) {
    painter.rect_filled(r, 2.0, bg);
    let cx = r.left() + r.width() * 0.36;
    let t = (r.height() * 0.22).max(2.0);
    painter.line_segment(
        [egui::pos2(cx, r.top()), egui::pos2(cx, r.bottom())],
        egui::Stroke::new(t, cross),
    );
    painter.line_segment(
        [egui::pos2(r.left(), r.center().y), egui::pos2(r.right(), r.center().y)],
        egui::Stroke::new(t, cross),
    );
}

pub fn country_display_name(code: &str, lang: windm_core::Language) -> String {
    let c = code.trim().to_ascii_uppercase();
    let zh = matches!(lang, windm_core::Language::ZhCn);
    let tw = matches!(lang, windm_core::Language::ZhTw);
    let ja = matches!(lang, windm_core::Language::Ja);
    let ko = matches!(lang, windm_core::Language::Ko);

    let name = match c.as_str() {
        "US" => {
            if zh || tw {
                "美国"
            } else if ja {
                "アメリカ"
            } else if ko {
                "미국"
            } else {
                "United States"
            }
        }
        "CN" => {
            if zh || tw || ja {
                "中国"
            } else if ko {
                "중국"
            } else {
                "China"
            }
        }
        "JP" => {
            if zh || tw || ja {
                "日本"
            } else if ko {
                "일본"
            } else {
                "Japan"
            }
        }
        "KR" => {
            if zh {
                "韩国"
            } else if tw {
                "韓國"
            } else if ja {
                "韓国"
            } else if ko {
                "한국"
            } else {
                "South Korea"
            }
        }
        "DE" => {
            if zh || tw {
                "德国"
            } else if ja {
                "ドイツ"
            } else if ko {
                "독일"
            } else {
                "Germany"
            }
        }
        "GB" => {
            if zh {
                "英国"
            } else if tw {
                "英國"
            } else if ja {
                "イギリス"
            } else if ko {
                "영국"
            } else {
                "United Kingdom"
            }
        }
        "FR" => {
            if zh || tw {
                "法国"
            } else if ja {
                "フランス"
            } else if ko {
                "프랑스"
            } else {
                "France"
            }
        }
        "SG" => {
            if zh || tw {
                "新加坡"
            } else if ja {
                "シンガポール"
            } else if ko {
                "싱가포르"
            } else {
                "Singapore"
            }
        }
        "NL" => {
            if zh {
                "荷兰"
            } else if tw {
                "荷蘭"
            } else if ja {
                "オランダ"
            } else if ko {
                "네덜란드"
            } else {
                "Netherlands"
            }
        }
        "CA" => {
            if zh || tw {
                "加拿大"
            } else if ja {
                "カナダ"
            } else if ko {
                "캐나다"
            } else {
                "Canada"
            }
        }
        "AU" => {
            if zh {
                "澳大利亚"
            } else if tw {
                "澳洲"
            } else if ja {
                "オーストラリア"
            } else if ko {
                "호주"
            } else {
                "Australia"
            }
        }
        "RU" => {
            if zh {
                "俄罗斯"
            } else if tw {
                "俄羅斯"
            } else if ja {
                "ロシア"
            } else if ko {
                "러시아"
            } else {
                "Russia"
            }
        }
        "HK" => {
            if zh || tw || ja {
                "香港"
            } else if ko {
                "홍콩"
            } else {
                "Hong Kong"
            }
        }
        "TW" => {
            if zh {
                "台湾"
            } else if tw {
                "台灣"
            } else if ja {
                "台湾"
            } else if ko {
                "대만"
            } else {
                "Taiwan"
            }
        }
        "IN" => {
            if zh || tw {
                "印度"
            } else if ja {
                "インド"
            } else if ko {
                "인도"
            } else {
                "India"
            }
        }
        "BR" => {
            if zh || tw {
                "巴西"
            } else if ja {
                "ブラジル"
            } else if ko {
                "브라질"
            } else {
                "Brazil"
            }
        }
        "SE" => {
            if zh || tw {
                "瑞典"
            } else if ja {
                "スウェーデン"
            } else if ko {
                "스웨덴"
            } else {
                "Sweden"
            }
        }
        "CH" => {
            if zh || tw {
                "瑞士"
            } else if ja {
                "スイス"
            } else if ko {
                "스위스"
            } else {
                "Switzerland"
            }
        }
        "IE" => {
            if zh {
                "爱尔兰"
            } else if tw {
                "愛爾蘭"
            } else if ja {
                "アイルランド"
            } else if ko {
                "아일랜드"
            } else {
                "Ireland"
            }
        }
        "FI" => {
            if zh {
                "芬兰"
            } else if tw {
                "芬蘭"
            } else if ja {
                "フィンランド"
            } else if ko {
                "핀란드"
            } else {
                "Finland"
            }
        }
        "PL" => {
            if zh {
                "波兰"
            } else if tw {
                "波蘭"
            } else if ja {
                "ポーランド"
            } else if ko {
                "폴란드"
            } else {
                "Poland"
            }
        }
        "IT" => {
            if zh {
                "意大利"
            } else if tw {
                "義大利"
            } else if ja {
                "イタリア"
            } else if ko {
                "이탈리아"
            } else {
                "Italy"
            }
        }
        "ES" => {
            if zh || tw {
                "西班牙"
            } else if ja {
                "スペイン"
            } else if ko {
                "스페인"
            } else {
                "Spain"
            }
        }
        "UA" => {
            if zh {
                "乌克兰"
            } else if tw {
                "烏克蘭"
            } else if ja {
                "ウクライナ"
            } else if ko {
                "우크라이나"
            } else {
                "Ukraine"
            }
        }
        "NO" => {
            if zh || tw {
                "挪威"
            } else if ja {
                "ノルウェー"
            } else if ko {
                "노르웨이"
            } else {
                "Norway"
            }
        }
        "DK" => {
            if zh {
                "丹麦"
            } else if tw {
                "丹麥"
            } else if ja {
                "デンマーク"
            } else if ko {
                "덴마크"
            } else {
                "Denmark"
            }
        }
        "BE" => {
            if zh || tw {
                "比利时"
            } else if ja {
                "ベルギー"
            } else if ko {
                "벨기에"
            } else {
                "Belgium"
            }
        }
        "AT" => {
            if zh {
                "奥地利"
            } else if tw {
                "奧地利"
            } else if ja {
                "オーストリア"
            } else if ko {
                "오스트리아"
            } else {
                "Austria"
            }
        }
        _ => return c,
    };
    name.to_string()
}
