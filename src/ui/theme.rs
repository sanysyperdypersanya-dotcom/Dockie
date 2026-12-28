//! Docker-harbor palette and egui styling for Dockie.
//!
//! Deep Docker-blue surfaces, three cool text roles and the Docker cyan
//! accent. Container accent strips are the only other colour moment.

use egui::{Color32, CornerRadius, Stroke, Visuals};

/// Deepest surface: sidebar and top bar.
pub const BG_DEEP: Color32 = Color32::from_rgb(0x07, 0x12, 0x1f);
/// Page background: Docker navy blue.
pub const BG: Color32 = Color32::from_rgb(0x0b, 0x1a, 0x2b);
/// Cards, inputs, popups.
pub const SURFACE: Color32 = Color32::from_rgb(0x10, 0x23, 0x38);
/// Raised surface: active rows, hover states.
pub const SURFACE_HI: Color32 = Color32::from_rgb(0x17, 0x30, 0x4a);
/// Quiet hairline borders.
pub const BORDER: Color32 = Color32::from_rgb(0x22, 0x3f, 0x5a);
pub const BORDER_STRONG: Color32 = Color32::from_rgb(0x34, 0x55, 0x6f);

/// Primary text.
pub const TEXT: Color32 = Color32::from_rgb(0xe8, 0xf1, 0xf8);
/// Secondary text.
pub const SECONDARY: Color32 = Color32::from_rgb(0x9f, 0xb3, 0xc8);
/// Muted text, icons and captions.
pub const MUTED: Color32 = Color32::from_rgb(0x7f, 0x9a, 0xb3);

/// Docker cyan accent.
pub const ACCENT: Color32 = Color32::from_rgb(0x0d, 0xb7, 0xed);
/// Toned running state.
pub const GREEN: Color32 = Color32::from_rgb(0x4c, 0xc3, 0x8a);
/// Toned paused state.
pub const AMBER: Color32 = Color32::from_rgb(0xd8, 0x9b, 0x4b);
/// Toned error colour.
pub const DANGER: Color32 = Color32::from_rgb(0xf0, 0x71, 0x78);

/// Muted container strip colours. Each tab keeps a deterministic strip.
const CONTAINER_ACCENTS: [Color32; 5] = [
    ACCENT,
    Color32::from_rgb(0x5b, 0x9b, 0xd5),
    Color32::from_rgb(0x4c, 0xae, 0x9c),
    Color32::from_rgb(0xd8, 0x9b, 0x4b),
    Color32::from_rgb(0x8a, 0x9a, 0x6b),
];

/// Deterministic accent colour for a container tab.
pub fn container_accent(tab_id: u64) -> Color32 {
    CONTAINER_ACCENTS[(tab_id as usize) % CONTAINER_ACCENTS.len()]
}

/// Installs the dark Docker-blue visuals on the egui context.
pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::ThemePreference::Dark);
    let mut v = Visuals::dark();
    v.dark_mode = true;
    v.override_text_color = Some(TEXT);
    v.weak_text_color = Some(SECONDARY);
    v.window_fill = BG;
    v.panel_fill = BG_DEEP;
    v.extreme_bg_color = SURFACE;
    v.text_edit_bg_color = Some(SURFACE);
    v.faint_bg_color = SURFACE;
    v.code_bg_color = SURFACE;
    v.window_stroke = Stroke::new(1.0_f32, BORDER);
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(10);
    v.hyperlink_color = ACCENT;
    v.warn_fg_color = AMBER;
    v.error_fg_color = DANGER;
    v.selection.bg_fill = Color32::from_rgb(0x14, 0x3a, 0x52);
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    v.window_shadow = egui::Shadow {
        offset: [0, 12],
        blur: 32,
        spread: 0,
        color: Color32::from_black_alpha(120),
    };
    v.popup_shadow = egui::Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(120),
    };

    v.widgets.noninteractive.bg_fill = BG_DEEP;
    v.widgets.noninteractive.weak_bg_fill = BG_DEEP;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.noninteractive.corner_radius = CornerRadius::same(8);
    v.widgets.noninteractive.expansion = 0.0;

    v.widgets.inactive.bg_fill = SURFACE;
    v.widgets.inactive.weak_bg_fill = SURFACE;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.inactive.corner_radius = CornerRadius::same(8);
    v.widgets.inactive.expansion = 0.0;

    v.widgets.hovered.bg_fill = SURFACE_HI;
    v.widgets.hovered.weak_bg_fill = SURFACE_HI;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    v.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, TEXT);
    v.widgets.hovered.corner_radius = CornerRadius::same(8);
    v.widgets.hovered.expansion = 0.0;

    v.widgets.active.bg_fill = SURFACE_HI;
    v.widgets.active.weak_bg_fill = SURFACE_HI;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    v.widgets.active.fg_stroke = Stroke::new(1.5_f32, TEXT);
    v.widgets.active.corner_radius = CornerRadius::same(8);
    v.widgets.active.expansion = 0.0;

    v.widgets.open.bg_fill = SURFACE;
    v.widgets.open.weak_bg_fill = SURFACE;
    v.widgets.open.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.open.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.open.corner_radius = CornerRadius::same(8);
    v.widgets.open.expansion = 0.0;

    ctx.set_visuals(v);
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(10.0, 6.0);
        style.spacing.interact_size.y = 32.0;
        style.spacing.menu_margin = egui::Margin::same(6);
    });
}
