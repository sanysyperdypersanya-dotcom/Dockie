//! The bottom "dock": every tab is drawn as a minimalist shipping container
//! with a colour-coded accent strip and a status dot (green = running,
//! amber = paused). Right-click opens the container lifecycle menu.

use std::collections::HashSet;

use egui::scroll_area::ScrollBarVisibility;
use egui::{
    Align, Button, Color32, CornerRadius, FontId, Frame, Layout, Margin, Panel, Rect, RichText,
    ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use dockie::tabs::{TabEntry, TabList};

use super::{theme, truncate_with_ellipsis, UiAction, TABS_HEIGHT};

const TAB_HEIGHT: f32 = 28.0;
const TAB_RADIUS: u8 = 8;

/// Draws the bottom dock: one container per tab, then "+" to spawn a new one.
/// When the active container changes, the dock scrolls it into view.
pub fn tab_strip(
    ui: &mut Ui,
    tabs: &TabList,
    active: Option<u64>,
    seen_active: &mut Option<u64>,
    paused: &HashSet<u64>,
    actions: &mut Vec<UiAction>,
) {
    // `seen_active` is the active container already fully scrolled into view.
    let want_scroll = *seen_active != active;
    let frame = Frame::new()
        .fill(theme::BG_DEEP)
        .inner_margin(Margin { left: 8, right: 8, top: 1, bottom: 5 });

    Panel::bottom("dockie_tabs")
        .exact_size(TABS_HEIGHT)
        .frame(frame)
        .show_inside(ui, |ui| {
            // Subtle divider between the page and the dock.
            let dock_rect = ui.max_rect();
            ui.painter().hline(
                dock_rect.x_range(),
                dock_rect.top(),
                Stroke::new(1.0_f32, theme::BORDER.gamma_multiply(0.7)),
            );

            ui.allocate_ui_with_layout(
                ui.available_size(),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let plus_width = 34.0;
                    let scroll_width = (ui.available_width() - plus_width).max(40.0);
                    ScrollArea::horizontal()
                        .id_salt("dockie_tab_scroll")
                        .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
                        .max_width(scroll_width)
                        .max_height(TABS_HEIGHT - 4.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.horizontal_centered(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                let mut active_rect: Option<Rect> = None;
                                for tab in tabs.tabs() {
                                    let is_active = active == Some(tab.id);
                                    let tab_rect = container_tab(
                                        ui,
                                        tab,
                                        is_active,
                                        paused.contains(&tab.id),
                                        actions,
                                    );
                                    if is_active {
                                        active_rect = Some(tab_rect);
                                    }
                                }
                                if want_scroll {
                                    if let Some(rect) = active_rect {
                                        // Keep the active container visible when
                                        // there are more tabs than fit. The scroll
                                        // target is renewed each frame until the
                                        // tab is fully on screen, so resizes and
                                        // late title changes cannot leave it half
                                        // hidden.
                                        let clip = ui.clip_rect();
                                        let visible = clip.min.x <= rect.min.x
                                            && rect.max.x <= clip.max.x
                                            && clip.min.y <= rect.min.y
                                            && rect.max.y <= clip.max.y;
                                        if visible {
                                            *seen_active = active;
                                        } else {
                                            ui.scroll_to_rect(rect, None);
                                        }
                                    }
                                }
                            });
                        });

                    let plus = ui
                        .add(
                            Button::new(RichText::new("+").size(17.0))
                                .frame(false)
                                .min_size(Vec2::splat(28.0)),
                        )
                        .on_hover_text("Новий контейнер (Ctrl+T)");
                    if plus.clicked() {
                        actions.push(UiAction::NewTab);
                    }
                },
            );
        });
}

fn tab_title(tab: &TabEntry) -> String {
    if !tab.title.is_empty() {
        tab.title.clone()
    } else if !tab.url.is_empty() {
        tab.url.clone()
    } else {
        "Нова вкладка".to_string()
    }
}

fn container_tab(
    ui: &mut Ui,
    tab: &TabEntry,
    is_active: bool,
    is_paused: bool,
    actions: &mut Vec<UiAction>,
) -> Rect {
    let full_title = tab_title(tab);
    let label = truncate_with_ellipsis(&full_title, 24);
    let text_color = if is_paused {
        theme::MUTED
    } else if is_active {
        theme::TEXT
    } else {
        Color32::from_rgb(0xcb, 0xd5, 0xe1)
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label, FontId::proportional(13.5), text_color);

    // Geometry: [pad][dot][gap][title][gap][close button][pad]
    let pad_left = 11.0;
    let dot = 8.0;
    let gap = 7.0;
    let close_w = 20.0;
    let pad_right = 4.0;
    let content = galley.size().x + 4.0;
    let width = (pad_left + dot + gap + content + 4.0 + close_w + pad_right).min(252.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, TAB_HEIGHT), Sense::click());
    let response = response.on_hover_text(&full_title);

    let painter = ui.painter();
    let rounding = CornerRadius::same(TAB_RADIUS);

    // Container body.
    let bg = if is_active {
        theme::SURFACE
    } else if response.hovered() {
        Color32::from_rgb(0x16, 0x21, 0x37)
    } else {
        Color32::from_rgb(0x11, 0x1a, 0x2e)
    };
    let border = if is_active {
        theme::CYAN.gamma_multiply(0.75)
    } else if response.hovered() {
        theme::BORDER
    } else {
        Color32::from_rgb(0x1c, 0x27, 0x3d)
    };
    painter.rect_filled(rect, rounding, bg);

    // Colour-coded accent strip on the left edge.
    let accent = theme::container_accent(tab.id);
    let strip = Rect::from_min_max(
        egui::pos2(rect.left() + 0.0, rect.top() + 5.0),
        egui::pos2(rect.left() + 3.0, rect.bottom() - 5.0),
    );
    painter.rect_filled(
        strip,
        CornerRadius::same(2),
        if is_active {
            accent
        } else {
            accent.gamma_multiply(0.55)
        },
    );
    painter.rect_stroke(rect, rounding, Stroke::new(1.0_f32, border), StrokeKind::Inside);

    // Status dot: green = running, amber = paused.
    let status = if is_paused { theme::AMBER } else { theme::GREEN };
    let dot_center = egui::pos2(rect.left() + pad_left + dot / 2.0, rect.center().y);
    if is_active && !is_paused {
        painter.circle_stroke(dot_center, 5.5, Stroke::new(1.2_f32, status.gamma_multiply(0.4)));
    }
    painter.circle_filled(
        dot_center,
        3.5,
        if is_active || is_paused {
            status
        } else {
            status.gamma_multiply(0.8)
        },
    );

    // Title.
    let text_pos = egui::pos2(
        rect.left() + pad_left + dot + gap,
        rect.center().y - galley.size().y / 2.0,
    );
    let text_clip = Rect::from_min_max(
        egui::pos2(text_pos.x, rect.top()),
        egui::pos2(rect.right() - close_w - pad_right - 2.0, rect.bottom()),
    );
    painter
        .with_clip_rect(text_clip)
        .galley(text_pos, galley, text_color);

    // Close button ("×" drawn with two strokes so it is crisp at any DPI).
    let close_center = egui::pos2(rect.right() - pad_right - close_w / 2.0, rect.center().y);
    let close_rect = Rect::from_center_size(close_center, Vec2::splat(close_w));
    let close = ui.interact(close_rect, response.id.with("close"), Sense::click());
    let close = close.on_hover_text("Зупинити й видалити (Ctrl+W)");
    if close.hovered() || close.is_pointer_button_down_on() {
        ui.painter()
            .rect_filled(close_rect, CornerRadius::same(5), theme::SURFACE_HI);
    }
    let cross_color = if close.hovered() {
        theme::TEXT
    } else {
        theme::MUTED
    };
    let s = 3.3;
    let stroke = Stroke::new(1.5_f32, cross_color);
    ui.painter()
        .line_segment([close_center + Vec2::new(-s, -s), close_center + Vec2::new(s, s)], stroke);
    ui.painter()
        .line_segment([close_center + Vec2::new(-s, s), close_center + Vec2::new(s, -s)], stroke);

    // Clicks.
    if close.clicked() || close.middle_clicked() || response.middle_clicked() {
        actions.push(UiAction::CloseTab(tab.id));
    } else if response.clicked() {
        if is_active {
            if is_paused {
                actions.push(UiAction::ResumeTab(tab.id));
            }
        } else {
            actions.push(UiAction::ActivateTab(tab.id));
        }
    }

    // Container lifecycle context menu (right click).
    response.context_menu(|ui| {
        ui.set_min_width(210.0);
        if is_paused {
            if ui.button("Продовжити контейнер").clicked() {
                actions.push(UiAction::ResumeTab(tab.id));
                ui.close();
            }
        } else if ui.button("Пауза контейнера").clicked() {
            actions.push(UiAction::PauseTab(tab.id));
            ui.close();
        }
        if ui
            .button("Перезапустити (скинути кеш)")
            .on_hover_text("Як docker restart: перезавантажити сторінку без кешу")
            .clicked()
        {
            actions.push(UiAction::RestartTab(tab.id));
            ui.close();
        }
        if ui
            .button("Дублювати контейнер")
            .on_hover_text("Відкрити копію цієї вкладки в новому контейнері")
            .clicked()
        {
            actions.push(UiAction::DuplicateTab(tab.id));
            ui.close();
        }
        ui.separator();
        if ui
            .button(RichText::new("Зупинити й видалити").color(theme::DANGER))
            .on_hover_text("Закрити вкладку (як docker rm -f)")
            .clicked()
        {
            actions.push(UiAction::CloseTab(tab.id));
            ui.close();
        }
    });

    rect
}
