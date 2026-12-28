//! The top Chrome-like tab strip: open tabs, close buttons and the "+" button.
//! Stored tabs in container shelves live in `dock.rs`.

use std::collections::HashSet;

use egui::scroll_area::ScrollBarVisibility;
use egui::{
    Align, Color32, CornerRadius, FontId, Frame, Layout, Margin, Panel, Rect, Response, RichText,
    ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use dockie::tabs::{Container, TabEntry, TabList};

use super::{theme, truncate_with_ellipsis, UiAction};

pub const TAB_BAR_HEIGHT: f32 = 40.0;
const TAB_HEIGHT: f32 = 34.0;
const TAB_GAP: f32 = 4.0;
const TAB_RADIUS: u8 = 8;

fn tab_title(tab: &TabEntry) -> String {
    if !tab.title.is_empty() {
        tab.title.clone()
    } else if !tab.url.is_empty() {
        tab.url.clone()
    } else {
        "Нова вкладка".to_string()
    }
}

/// Draws the horizontal strip of open tabs above the address toolbar.
pub fn show(
    ui: &mut Ui,
    tabs: &TabList,
    active: Option<u64>,
    paused: &HashSet<u64>,
    actions: &mut Vec<UiAction>,
) {
    let frame = Frame::new()
        .fill(theme::BG_DEEP)
        .inner_margin(Margin {
            left: 10,
            right: 10,
            top: 4,
            bottom: 2,
        });

    Panel::top("dockie_tab_bar")
        .exact_size(TAB_BAR_HEIGHT)
        .frame(frame)
        .show_inside(ui, |ui| {
            let bar = ui.max_rect();
            ui.painter().hline(
                bar.x_range(),
                bar.bottom() + 2.0,
                Stroke::new(1.0_f32, theme::BORDER),
            );

            ui.allocate_ui_with_layout(
                ui.available_size(),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = TAB_GAP;

                    let count = tabs.len();
                    let count_f = count.max(1) as f32;
                    let plus_width = 32.0;
                    let tabs_avail = (ui.available_width() - plus_width - TAB_GAP).max(40.0);
                    let tab_width = ((tabs_avail - TAB_GAP * (count_f - 1.0)) / count_f)
                        .clamp(72.0, 220.0);
                    let content_width = if count == 0 {
                        0.0
                    } else {
                        count_f * tab_width + TAB_GAP * (count_f - 1.0)
                    };
                    let area_width = content_width.min(tabs_avail);

                    if count > 0 {
                        ui.allocate_ui_with_layout(
                            Vec2::new(area_width, TAB_HEIGHT),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ScrollArea::horizontal()
                                    .id_salt("dockie_top_tabs_scroll")
                                    .max_width(area_width)
                                    .max_height(TAB_HEIGHT)
                                    .min_scrolled_height(TAB_HEIGHT)
                                    .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = TAB_GAP;
                                            for tab in tabs.tabs() {
                                                open_tab(
                                                    ui,
                                                    tab,
                                                    tabs.containers(),
                                                    active == Some(tab.id),
                                                    paused.contains(&tab.id),
                                                    tab_width,
                                                    actions,
                                                );
                                            }
                                        });
                                    });
                            },
                        );
                    }

                    let plus = new_tab_button(ui);
                    if plus.clicked() {
                        actions.push(UiAction::NewTab);
                    }
                },
            );
        });
}

fn new_tab_button(ui: &mut Ui) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
    let hovered = response.hovered();
    if hovered {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), theme::SURFACE_HI);
    }
    let color = if hovered { theme::TEXT } else { theme::SECONDARY };
    let painter = ui.painter();
    let center = rect.center();
    let stroke = Stroke::new(1.6_f32, color);
    let s = 4.5;
    painter.line_segment(
        [center + Vec2::new(-s, 0.0), center + Vec2::new(s, 0.0)],
        stroke,
    );
    painter.line_segment(
        [center + Vec2::new(0.0, -s), center + Vec2::new(0.0, s)],
        stroke,
    );
    response.on_hover_text("Нова вкладка (Ctrl+T)")
}

#[allow(clippy::too_many_arguments)]
fn open_tab(
    ui: &mut Ui,
    tab: &TabEntry,
    containers: &[Container],
    is_active: bool,
    is_paused: bool,
    width: f32,
    actions: &mut Vec<UiAction>,
) -> Rect {
    let full_title = tab_title(tab);
    let label = truncate_with_ellipsis(&full_title, 22);

    let pad_left = 8.0;
    let dot = 6.0;
    let gap = 6.0;
    let close_w = 20.0;
    let pad_right = 4.0;

    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, TAB_HEIGHT), Sense::click());
    let response = response.on_hover_text(&full_title);

    let pointer_over = ui.rect_contains_pointer(rect);
    let hovered = !is_active && pointer_over;
    let text_color = if is_paused {
        theme::MUTED
    } else if is_active || pointer_over {
        theme::TEXT
    } else {
        theme::SECONDARY
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label, FontId::proportional(13.0), text_color);

    let painter = ui.painter();
    let rounding = CornerRadius::same(TAB_RADIUS);
    let bg = if is_active {
        theme::SURFACE_HI
    } else if hovered {
        theme::SURFACE
    } else {
        Color32::TRANSPARENT
    };
    let border = if is_active {
        theme::BORDER_STRONG
    } else if hovered {
        theme::BORDER
    } else {
        Color32::TRANSPARENT
    };
    painter.rect_filled(rect, rounding, bg);
    if border != Color32::TRANSPARENT {
        painter.rect_stroke(
            rect,
            rounding,
            Stroke::new(1.0_f32, border),
            StrokeKind::Inside,
        );
    }

    // Quiet colour-coded accent strip on the left edge.
    let accent = theme::container_accent(tab.id);
    let strip = Rect::from_min_max(
        egui::pos2(rect.left(), rect.top() + 8.0),
        egui::pos2(rect.left() + 3.0, rect.bottom() - 8.0),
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

    // Status dot: green = running, amber = paused.
    let status = if is_paused { theme::AMBER } else { theme::GREEN };
    let dot_center = egui::pos2(rect.left() + pad_left + dot / 2.0, rect.center().y);
    painter.circle_filled(dot_center, 3.0, status);

    let text_pos = egui::pos2(
        rect.left() + pad_left + dot + gap,
        rect.center().y - galley.size().y / 2.0,
    );
    let text_right = if is_active || pointer_over {
        rect.right() - close_w - pad_right - 2.0
    } else {
        rect.right() - 6.0
    };
    let text_clip = Rect::from_min_max(
        egui::pos2(text_pos.x, rect.top()),
        egui::pos2(text_right.max(text_pos.x + 1.0), rect.bottom()),
    );
    painter
        .with_clip_rect(text_clip)
        .galley(text_pos, galley, text_color);

    let show_close = is_active || pointer_over;
    let close_center = egui::pos2(rect.right() - pad_right - close_w / 2.0, rect.center().y);
    let close = if show_close {
        let close_rect = Rect::from_center_size(close_center, Vec2::splat(close_w));
        let close = ui.interact(close_rect, response.id.with("close"), Sense::click());
        let close = close.on_hover_text("Закрити вкладку (Ctrl+W)");
        if close.hovered() || close.is_pointer_button_down_on() {
            ui.painter()
                .rect_filled(close_rect, CornerRadius::same(5), theme::BORDER);
        }
        let cross_color = if close.hovered() {
            theme::TEXT
        } else {
            theme::MUTED
        };
        let s = 3.2;
        let stroke = Stroke::new(1.5_f32, cross_color);
        ui.painter().line_segment(
            [
                close_center + Vec2::new(-s, -s),
                close_center + Vec2::new(s, s),
            ],
            stroke,
        );
        ui.painter().line_segment(
            [
                close_center + Vec2::new(-s, s),
                close_center + Vec2::new(s, -s),
            ],
            stroke,
        );
        Some(close)
    } else {
        None
    };

    let close_clicked = close
        .as_ref()
        .is_some_and(|close| close.clicked() || close.middle_clicked());
    if close_clicked || response.middle_clicked() {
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

    response.context_menu(|ui| {
        ui.set_min_width(220.0);
        if is_paused {
            if ui.button("Продовжити вкладку").clicked() {
                actions.push(UiAction::ResumeTab(tab.id));
                ui.close();
            }
        } else if ui.button("Призупинити вкладку").clicked() {
            actions.push(UiAction::PauseTab(tab.id));
            ui.close();
        }
        if ui.button("Перезапустити (скинути кеш)").clicked() {
            actions.push(UiAction::RestartTab(tab.id));
            ui.close();
        }
        if ui.button("Дублювати вкладку").clicked() {
            actions.push(UiAction::DuplicateTab(tab.id));
            ui.close();
        }
        if !containers.is_empty() {
            ui.menu_button("Зберегти в контейнер", |ui| {
                for container in containers {
                    if ui.button(&container.name).clicked() {
                        actions.push(UiAction::StoreTab(tab.id, container.id, usize::MAX));
                        ui.close();
                    }
                }
            });
        }
        ui.separator();
        if ui
            .button(RichText::new("Закрити вкладку").color(theme::DANGER))
            .clicked()
        {
            actions.push(UiAction::CloseTab(tab.id));
            ui.close();
        }
    });

    rect
}
