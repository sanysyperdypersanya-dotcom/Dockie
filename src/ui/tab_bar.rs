//! The top Chrome-like tab strip: open tabs, close buttons and the "+" button.
//! Stored tabs in container shelves live in `dock.rs`.

use std::collections::HashSet;

use egui::scroll_area::ScrollBarVisibility;
use egui::{
    Align, Color32, CornerRadius, FontId, Frame, Key, Layout, Margin, Panel, Rect, Response,
    RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use dockie::tabs::{Container, TabEntry, TabList};

use super::{
    draw_drag_ghost, theme, truncate_with_ellipsis, DockDrag, DockDragItem, UiAction,
};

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DragEnd {
    Active,
    Commit,
    Cancel,
}

/// A drag finishes only when the primary button is up (or Escape cancels it).
/// Release events of other mouse buttons must not commit a drag.
pub(crate) fn drag_end_state(primary_down: bool, escape: bool) -> DragEnd {
    if escape {
        DragEnd::Cancel
    } else if primary_down {
        DragEnd::Active
    } else {
        DragEnd::Commit
    }
}

/// Index at which a tab would be inserted when dropped at `pointer_x`
/// (after removing `dragged_index`, when an open tab is being reordered).
pub(crate) fn horizontal_drop_index(
    rects: &[Rect],
    pointer_x: f32,
    dragged_index: Option<usize>,
) -> usize {
    let raw = rects
        .iter()
        .filter(|rect| rect.center().x < pointer_x)
        .count();
    match dragged_index {
        Some(source) => {
            let adjusted = if source < raw { raw - 1 } else { raw };
            adjusted.min(rects.len().saturating_sub(1))
        },
        None => raw.min(rects.len()),
    }
}

/// Draws the horizontal strip of open tabs above the address toolbar.
pub fn show(
    ui: &mut Ui,
    tabs: &TabList,
    active: Option<u64>,
    paused: &HashSet<u64>,
    drag: &mut DockDrag,
    sidebar_visible: bool,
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
                    let mut tab_rects: Vec<Rect> = Vec::new();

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
                                                let rect = open_tab(
                                                    ui,
                                                    tab,
                                                    tabs.containers(),
                                                    active == Some(tab.id),
                                                    paused.contains(&tab.id),
                                                    tab_width,
                                                    drag,
                                                    actions,
                                                );
                                                tab_rects.push(rect);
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

                    handle_top_drag(
                        ui,
                        tabs,
                        &tab_rects,
                        drag,
                        sidebar_visible,
                        actions,
                    );
                },
            );
        });
}

fn handle_top_drag(
    ui: &mut Ui,
    tabs: &TabList,
    tab_rects: &[Rect],
    drag: &mut DockDrag,
    sidebar_visible: bool,
    actions: &mut Vec<UiAction>,
) {
    let Some(item) = drag.item else {
        return;
    };
    let (pointer, primary_down, escape) = ui.input(|input| {
        (
            input.pointer.interact_pos(),
            input.pointer.primary_down(),
            input.key_pressed(Key::Escape),
        )
    });
    let end = drag_end_state(primary_down, escape);
    if matches!(end, DragEnd::Cancel) {
        drag.item = None;
        return;
    }
    let Some(pointer) = pointer else {
        if matches!(end, DragEnd::Commit) {
            drag.item = None;
        }
        return;
    };

    draw_drag_ghost(ui, tabs, item, pointer);

    let in_strip = pointer.y >= 0.0 && pointer.y <= TAB_BAR_HEIGHT + 6.0;
    if in_strip {
        match item {
            DockDragItem::OpenTab(tab_id) => {
                let dragged_index = tabs.index_of(tab_id);
                let index = horizontal_drop_index(tab_rects, pointer.x, dragged_index);
                draw_drop_line(ui, tab_rects, index);
                if matches!(end, DragEnd::Commit) {
                    actions.push(UiAction::MoveOpenTab(tab_id, index));
                    drag.item = None;
                }
            },
            DockDragItem::StoredTab(tab_id) => {
                let index = horizontal_drop_index(tab_rects, pointer.x, None);
                draw_drop_line(ui, tab_rects, index);
                if matches!(end, DragEnd::Commit) {
                    actions.push(UiAction::OpenStored(tab_id, index));
                    drag.item = None;
                }
            },
            DockDragItem::Container(_) => {
                if matches!(end, DragEnd::Commit) {
                    drag.item = None;
                }
            },
        }
        return;
    }

    if matches!(end, DragEnd::Commit) && !sidebar_visible {
        drag.item = None;
    }
}

fn draw_drop_line(ui: &Ui, tab_rects: &[Rect], index: usize) {
    let Some(first) = tab_rects.first() else {
        return;
    };
    let last = tab_rects.last().unwrap_or(first);
    let x = if index == 0 {
        first.left() - 2.0
    } else if index >= tab_rects.len() {
        last.right() + 2.0
    } else {
        (tab_rects[index - 1].right() + tab_rects[index].left()) / 2.0
    };
    ui.painter().line_segment(
        [
            egui::pos2(x, first.top() + 3.0),
            egui::pos2(x, first.bottom() - 3.0),
        ],
        Stroke::new(2.0_f32, theme::ACCENT),
    );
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
    drag: &mut DockDrag,
    actions: &mut Vec<UiAction>,
) -> Rect {
    let full_title = tab_title(tab);
    let label = truncate_with_ellipsis(&full_title, 22);

    let pad_left = 8.0;
    let dot = 6.0;
    let gap = 6.0;
    let close_w = 20.0;
    let pad_right = 4.0;

    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, TAB_HEIGHT), Sense::click_and_drag());
    let response = response.on_hover_text(&full_title);
    if response.drag_started() {
        drag.item = Some(DockDragItem::OpenTab(tab.id));
    }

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

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, Rect, Vec2};

    fn rects() -> Vec<Rect> {
        vec![
            Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(100.0, 34.0)),
            Rect::from_min_size(pos2(104.0, 0.0), Vec2::new(100.0, 34.0)),
            Rect::from_min_size(pos2(208.0, 0.0), Vec2::new(100.0, 34.0)),
        ]
    }

    #[test]
    fn drop_index_before_between_after() {
        let r = rects();
        assert_eq!(horizontal_drop_index(&r, 10.0, None), 0);
        assert_eq!(horizontal_drop_index(&r, 103.0, None), 1);
        assert_eq!(horizontal_drop_index(&r, 400.0, None), 3);
        assert_eq!(horizontal_drop_index(&[], 50.0, None), 0);
    }

    #[test]
    fn drop_index_crosses_tab_centers() {
        let r = rects();
        assert_eq!(horizontal_drop_index(&r, 51.0, None), 1);
        assert_eq!(horizontal_drop_index(&r, 155.0, None), 2);
        assert_eq!(horizontal_drop_index(&r, 207.0, None), 2);
    }

    #[test]
    fn drop_index_adjusts_when_dragging_right_or_left() {
        let r = rects();
        assert_eq!(horizontal_drop_index(&r, 10.0, Some(2)), 0);
        assert_eq!(horizontal_drop_index(&r, 400.0, Some(0)), 2);
        assert_eq!(horizontal_drop_index(&r, 155.0, Some(1)), 1);
        assert_eq!(horizontal_drop_index(&r, 60.0, Some(2)), 1);
    }

    #[test]
    fn drag_only_commits_when_primary_button_is_up() {
        assert_eq!(drag_end_state(true, false), DragEnd::Active);
        assert_eq!(drag_end_state(false, false), DragEnd::Commit);
        assert_eq!(drag_end_state(false, true), DragEnd::Cancel);
        assert_eq!(drag_end_state(true, true), DragEnd::Cancel);
    }
}
