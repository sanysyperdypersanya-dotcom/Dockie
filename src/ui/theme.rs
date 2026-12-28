//! Docker & Containers color palette and egui styling for Dockie.
//!
//! Palette:
//! - background `#0f172a` (deep slate), surfaces `#1e293b`
//! - accents `#0db7ed` (Docker cyan) and `#1d63ed` (active blue)
//! - statuses `#22c55e` (running), `#f59e0b` (paused), `#64748b` (stopped)
//! - text `#f8fafc`, muted `#94a3b8`

use egui::{Color32, CornerRadius, Stroke, Visuals};

pub const BG: Color32 = Color32::from_rgb(0x0f, 0x17, 0x2a);
/// A slightly deeper shade for the bottom "dock" strip.
pub const BG_DEEP: Color32 = Color32::from_rgb(0x0a, 0x11, 0x20);
/// Cards, inputs, tabs, popups.
pub const SURFACE: Color32 = Color32::from_rgb(0x1e, 0x29, 0x3b);
/// Hovered / raised surfaces.
pub const SURFACE_HI: Color32 = Color32::from_rgb(0x28, 0x36, 0x4c);
pub const BORDER: Color32 = Color32::from_rgb(0x33, 0x41, 0x55);
pub const CYAN: Color32 = Color32::from_rgb(0x0d, 0xb7, 0xed);
pub const BLUE: Color32 = Color32::from_rgb(0x1d, 0x63, 0xed);
pub const GREEN: Color32 = Color32::from_rgb(0x22, 0xc5, 0x5e);
pub const AMBER: Color32 = Color32::from_rgb(0xf5, 0x9e, 0x0b);
pub const GRAY: Color32 = Color32::from_rgb(0x64, 0x74, 0x8b);
pub const TEXT: Color32 = Color32::from_rgb(0xf8, 0xfa, 0xfc);
pub const MUTED: Color32 = Color32::from_rgb(0x94, 0xa3, 0xb8);
pub const DANGER: Color32 = Color32::from_rgb(0xf8, 0x71, 0x71);

/// Accent strip colors that color-code containers (tabs).
const CONTAINER_ACCENTS: [Color32; 5] = [
    CYAN,
    BLUE,
    Color32::from_rgb(0x14, 0xb8, 0xa6),
    Color32::from_rgb(0x38, 0xbd, 0xf8),
    Color32::from_rgb(0x81, 0x8c, 0xf8),
];

/// Deterministic accent colour for a container tab.
pub fn container_accent(tab_id: u64) -> Color32 {
    CONTAINER_ACCENTS[(tab_id as usize) % CONTAINER_ACCENTS.len()]
}

/// Installs the dark Docker-inspired visuals on the egui context. The theme is
/// pinned to dark so the system light theme cannot replace the palette.
pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::ThemePreference::Dark);
    let mut v = Visuals::dark();
    v.dark_mode = true;
    v.override_text_color = Some(TEXT);
    v.weak_text_color = Some(MUTED);
    v.window_fill = BG;
    v.panel_fill = BG;
    v.extreme_bg_color = SURFACE;
    v.text_edit_bg_color = Some(SURFACE);
    v.faint_bg_color = SURFACE;
    v.code_bg_color = SURFACE;
    v.window_stroke = Stroke::new(1.0_f32, BORDER);
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(10);
    v.hyperlink_color = CYAN;
    v.warn_fg_color = AMBER;
    v.error_fg_color = DANGER;
    v.selection.bg_fill = BLUE;
    v.selection.stroke = Stroke::new(1.0_f32, TEXT);
    v.window_shadow = egui::Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(120),
    };
    v.popup_shadow = egui::Shadow {
        offset: [0, 8],
        blur: 22,
        spread: 0,
        color: Color32::from_black_alpha(140),
    };

    v.widgets.noninteractive.bg_fill = BG;
    v.widgets.noninteractive.weak_bg_fill = BG;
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
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, CYAN.gamma_multiply(0.7));
    v.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, TEXT);
    v.widgets.hovered.corner_radius = CornerRadius::same(8);
    v.widgets.hovered.expansion = 0.0;

    v.widgets.active.bg_fill = SURFACE_HI;
    v.widgets.active.weak_bg_fill = SURFACE_HI;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, CYAN);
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
        style.spacing.item_spacing = egui::vec2(6.0, 6.0);
        style.spacing.button_padding = egui::vec2(8.0, 4.0);
        style.spacing.interact_size.y = 24.0;
        style.spacing.menu_margin = egui::Margin::same(6);
    });
}
