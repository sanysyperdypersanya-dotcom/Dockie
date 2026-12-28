//! The left "Ship" sidebar: container folders holding tabs. Every tab keeps
//! a quiet colour-coded accent strip and status dot (green = running,
//! amber = paused). Tabs can be dragged between folders and folders can be
//! reordered under Ship; right-click opens the tab or folder menu.

use std::collections::HashSet;

use egui::scroll_area::ScrollBarVisibility;
use egui::{
    Align, Color32, CornerRadius, FontId, Frame, Id, Key, Layout, Margin, Order, Panel, Rect,
    Response, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, Vec2,
};
use dockie::tabs::{Container, TabEntry, TabList};

use super::{theme, truncate_with_ellipsis, ContainerRename, DockDrag, DockDragItem, UiAction};

pub const SIDEBAR_WIDTH: f32 = 248.0;
const TAB_HEIGHT: f32 = 32.0;
const FOLDER_HEIGHT: f32 = 32.0;
const TAB_RADIUS: u8 = 8;

enum Indicator {
    Line { x0: f32, x1: f32, y: f32 },
    Rect(Rect),
}

struct DropPlan {
    indicator: Indicator,
    action: UiAction,
}

/// Draws the left sidebar: the root `Ship` folder, its container folders and
/// the tabs inside each expanded folder.
pub fn tab_strip(
    ui: &mut Ui,
    tabs: &TabList,
    active: Option<u64>,
    paused: &HashSet<u64>,
    renaming: &mut Option<ContainerRename>,
    drag: &mut DockDrag,
    actions: &mut Vec<UiAction>,
) {
    let frame = Frame::new()
        .fill(theme::BG_DEEP)
        .inner_margin(Margin::same(12));

    Panel::left("dockie_sidebar")
        .resizable(true)
        .default_size(SIDEBAR_WIDTH)
        .size_range(200.0..=320.0)
        .frame(frame)
        .show_inside(ui, |ui| {
            let panel_rect = ui.max_rect();
            ui.painter().vline(
                panel_rect.right(),
                panel_rect.y_range(),
                Stroke::new(1.0_f32, theme::BORDER),
            );

            ui.horizontal(|ui| {
                ui.label(RichText::new("Ship").size(15.0).color(theme::TEXT));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let add = new_folder_button(ui);
                    if add.clicked() {
                        actions.push(UiAction::NewContainer);
                    }
                });
            });
            ui.add_space(8.0);
            let divider = ui.available_rect_before_wrap();
            ui.painter().hline(
                divider.x_range(),
                divider.top(),
                Stroke::new(1.0_f32, theme::BORDER),
            );
            ui.add_space(4.0);

            ScrollArea::vertical()
                .id_salt("dockie_sidebar_scroll")
                .scroll_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let mut headers: Vec<(u64, Rect)> = Vec::new();
                    let mut blocks: Vec<(u64, Rect)> = Vec::new();
                    let mut tab_rects: Vec<(u64, Rect)> = Vec::new();

                    if tabs.containers().is_empty() {
                        ui.label(
                            RichText::new("Папок ще немає")
                                .size(12.0)
                                .color(theme::MUTED),
                        );
                    }
                    for container in tabs.containers() {
                        let block_top = ui.cursor().min.y;
                        let header_rect =
                            folder_row(ui, container, tabs, renaming, drag, actions);
                        headers.push((container.id, header_rect));
                        if !container.collapsed {
                            ui.indent(("dockie_folder", container.id), |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                let mut count = 0;
                                for tab in tabs.tabs_in(container.id) {
                                    count += 1;
                                    let rect = container_tab(
                                        ui,
                                        tab,
                                        tabs.containers(),
                                        active == Some(tab.id),
                                        paused.contains(&tab.id),
                                        drag,
                                        actions,
                                    );
                                    tab_rects.push((tab.id, rect));
                                }
                                if count == 0 {
                                    ui.label(
                                        RichText::new("Порожньо")
                                            .size(12.0)
                                            .color(theme::MUTED),
                                    );
                                }
                            });
                        }
                        let block_bottom = ui.cursor().min.y;
                        let x0 = ui.max_rect().left();
                        let x1 = ui.max_rect().right();
                        blocks.push((
                            container.id,
                            Rect::from_min_max(
                                egui::pos2(x0, block_top),
                                egui::pos2(x1, block_bottom),
                            ),
                        ));
                    }

                    handle_drag(
                        ui,
                        tabs,
                        drag,
                        &headers,
                        &blocks,
                        &tab_rects,
                        actions,
                    );
                });
        });
}

fn handle_drag(
    ui: &mut Ui,
    tabs: &TabList,
    drag: &mut DockDrag,
    headers: &[(u64, Rect)],
    blocks: &[(u64, Rect)],
    tab_rects: &[(u64, Rect)],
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
    let sidebar = ui.max_rect();
    let plan = if escape {
        None
    } else if let Some(pointer) = pointer {
        if pointer.x >= sidebar.left() - 12.0 && pointer.x <= sidebar.right() + 12.0 {
            match item {
                DockDragItem::Tab(tab_id) => {
                    tab_drop_plan(tabs, tab_id, pointer, headers, blocks, tab_rects)
                },
                DockDragItem::Container(container_id) => {
                    container_drop_plan(tabs, container_id, pointer, blocks, sidebar)
                },
            }
        } else {
            None
        }
    } else {
        None
    };

    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);

    if let Some(plan) = &plan {
        let painter = ui.painter();
        match &plan.indicator {
            Indicator::Line { x0, x1, y } => {
                painter.line_segment(
                    [egui::pos2(*x0, *y), egui::pos2(*x1, *y)],
                    Stroke::new(2.0_f32, theme::ACCENT),
                );
                painter.circle_filled(egui::pos2(*x0 + 2.0, *y), 3.0, theme::ACCENT);
            },
            Indicator::Rect(rect) => {
                painter.rect_stroke(
                    *rect,
                    CornerRadius::same(8),
                    Stroke::new(1.5_f32, theme::ACCENT),
                    StrokeKind::Inside,
                );
            },
        }
    }

    if let Some(pointer) = pointer {
        draw_ghost(ui, tabs, item, pointer);
    }

    if escape || !primary_down {
        if !escape {
            if let Some(plan) = plan {
                actions.push(plan.action);
            }
        }
        drag.item = None;
    }
}

fn tab_drop_plan(
    tabs: &TabList,
    tab_id: u64,
    pointer: egui::Pos2,
    headers: &[(u64, Rect)],
    blocks: &[(u64, Rect)],
    tab_rects: &[(u64, Rect)],
) -> Option<DropPlan> {
    let source_container = tabs.container_of(tab_id)?;
    let source_pos = tabs
        .tabs_in(source_container)
        .position(|tab| tab.id == tab_id)?;

    // Dropping on a folder header appends the tab to that folder.
    if let Some((container_id, rect)) = headers
        .iter()
        .find(|(_, rect)| rect.expand(2.0).contains(pointer))
    {
        let target_count = tabs.tabs_in(*container_id).count();
        let mut index = target_count;
        if *container_id == source_container && source_pos < index {
            index -= 1;
        }
        return Some(DropPlan {
            indicator: Indicator::Rect(*rect),
            action: UiAction::MoveTabTo(tab_id, *container_id, index),
        });
    }

    // Dropping inside a folder's tab area inserts before/after a tab.
    let (container_id, block_rect) = blocks.iter().find(|(_, rect)| rect.contains(pointer))?;
    let target_rects: Vec<(u64, Rect)> = tab_rects
        .iter()
        .filter(|(id, _)| tabs.container_of(*id) == Some(*container_id))
        .copied()
        .collect();
    let original_index = target_rects
        .iter()
        .filter(|(_, rect)| rect.center().y < pointer.y)
        .count();
    let mut index = original_index;
    if *container_id == source_container && source_pos < index {
        index -= 1;
    }
    let line_y = if target_rects.is_empty() {
        block_rect.bottom() - 2.0
    } else if original_index == 0 {
        target_rects[0].1.top() - 1.0
    } else if original_index >= target_rects.len() {
        target_rects[target_rects.len() - 1].1.bottom() + 1.0
    } else {
        let prev = target_rects[original_index - 1].1;
        let next = target_rects[original_index].1;
        (prev.bottom() + next.top()) / 2.0
    };
    Some(DropPlan {
        indicator: Indicator::Line {
            x0: block_rect.left(),
            x1: block_rect.right(),
            y: line_y,
        },
        action: UiAction::MoveTabTo(tab_id, *container_id, index),
    })
}

fn container_drop_plan(
    tabs: &TabList,
    container_id: u64,
    pointer: egui::Pos2,
    blocks: &[(u64, Rect)],
    sidebar: Rect,
) -> Option<DropPlan> {
    let source_index = tabs
        .containers()
        .iter()
        .position(|container| container.id == container_id)?;
    let first = blocks.first()?.1;
    let last = blocks.last()?.1;
    if pointer.y < first.top() - 8.0
        || pointer.y > last.bottom() + 8.0
        || pointer.x < sidebar.left()
        || pointer.x > sidebar.right()
    {
        return None;
    }
    let slot = blocks
        .iter()
        .filter(|(_, rect)| rect.center().y < pointer.y)
        .count();
    let target_index = if source_index < slot { slot - 1 } else { slot };
    let line_y = if slot < blocks.len() {
        blocks[slot].1.top() - 2.0
    } else {
        last.bottom() + 2.0
    };
    Some(DropPlan {
        indicator: Indicator::Line {
            x0: sidebar.left(),
            x1: sidebar.right(),
            y: line_y,
        },
        action: UiAction::MoveContainer(container_id, target_index),
    })
}

fn draw_ghost(ui: &Ui, tabs: &TabList, item: DockDragItem, pointer: egui::Pos2) {
    let (label, accent) = match item {
        DockDragItem::Tab(tab_id) => {
            let title = tabs.get(tab_id).map(tab_title).unwrap_or_default();
            (truncate_with_ellipsis(&title, 22), theme::container_accent(tab_id))
        },
        DockDragItem::Container(container_id) => {
            let name = tabs
                .container(container_id)
                .map(|container| container.name.clone())
                .unwrap_or_default();
            (truncate_with_ellipsis(&name, 22), theme::ACCENT)
        },
    };
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        Order::Tooltip,
        Id::new("dockie_drag_ghost"),
    ));
    let galley = painter.layout_no_wrap(label, FontId::proportional(13.0), theme::TEXT);
    let width = (galley.size().x + 32.0).min(220.0);
    let chip = Rect::from_min_size(pointer + Vec2::new(12.0, 12.0), Vec2::new(width, 28.0));
    painter.rect_filled(chip, CornerRadius::same(6), theme::SURFACE_HI);
    painter.rect_stroke(
        chip,
        CornerRadius::same(6),
        Stroke::new(1.0_f32, theme::BORDER_STRONG),
        StrokeKind::Inside,
    );
    let strip = Rect::from_min_max(
        egui::pos2(chip.left(), chip.top() + 6.0),
        egui::pos2(chip.left() + 3.0, chip.bottom() - 6.0),
    );
    painter.rect_filled(strip, CornerRadius::same(2), accent);
    painter.galley(
        egui::pos2(chip.left() + 16.0, chip.center().y - galley.size().y / 2.0),
        galley,
        theme::TEXT,
    );
}

/// Light outlined action button in the sidebar header ("+ папка").
fn new_folder_button(ui: &mut Ui) -> Response {
    let label = "+ папка";
    let font = FontId::proportional(11.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), theme::SECONDARY);
    let size = Vec2::new(galley.size().x + 18.0, 22.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        CornerRadius::same(6),
        if hovered { theme::SURFACE_HI } else { theme::SURFACE },
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(
            1.0_f32,
            if hovered {
                theme::BORDER_STRONG
            } else {
                theme::BORDER
            },
        ),
        StrokeKind::Inside,
    );
    let color = if hovered { theme::TEXT } else { theme::SECONDARY };
    let galley = painter.layout_no_wrap(label.to_string(), font, color);
    painter.galley(
        egui::pos2(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        color,
    );
    response.on_hover_text("Нова папка")
}

/// Small dark pill with the number of tabs in a folder.
fn count_pill(ui: &mut Ui, count: usize) {
    let galley = ui.painter().layout_no_wrap(
        count.to_string(),
        FontId::monospace(10.5),
        theme::SECONDARY,
    );
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(galley.size().x + 11.0, 18.0),
        Sense::hover(),
    );
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(9), theme::SURFACE);
    painter.rect_stroke(
        rect,
        CornerRadius::same(9),
        Stroke::new(1.0_f32, theme::BORDER),
        StrokeKind::Inside,
    );
    painter.galley(
        egui::pos2(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        theme::SECONDARY,
    );
}

fn small_icon_button(ui: &mut Ui, hint: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), theme::SURFACE_HI);
    }
    let color = if response.hovered() {
        theme::TEXT
    } else {
        theme::SECONDARY
    };
    let painter = ui.painter();
    let center = rect.center();
    let stroke = Stroke::new(1.5_f32, color);
    painter.line_segment(
        [center + Vec2::new(-3.5, 0.0), center + Vec2::new(3.5, 0.0)],
        stroke,
    );
    painter.line_segment(
        [center + Vec2::new(0.0, -3.5), center + Vec2::new(0.0, 3.5)],
        stroke,
    );
    response.on_hover_text(hint)
}

fn chevron_button(ui: &mut Ui, collapsed: bool, hint: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), theme::SURFACE_HI);
    }
    let color = if response.hovered() {
        theme::TEXT
    } else {
        theme::MUTED
    };
    let painter = ui.painter();
    let center = rect.center();
    let stroke = Stroke::new(1.5_f32, color);
    if collapsed {
        painter.line_segment(
            [center + Vec2::new(-2.0, -4.0), center + Vec2::new(2.5, 0.0)],
            stroke,
        );
        painter.line_segment(
            [center + Vec2::new(2.5, 0.0), center + Vec2::new(-2.0, 4.0)],
            stroke,
        );
    } else {
        painter.line_segment(
            [center + Vec2::new(-4.0, -2.0), center + Vec2::new(0.0, 2.5)],
            stroke,
        );
        painter.line_segment(
            [center + Vec2::new(0.0, 2.5), center + Vec2::new(4.0, -2.0)],
            stroke,
        );
    }
    response.on_hover_text(hint)
}

fn folder_row(
    ui: &mut Ui,
    container: &Container,
    tabs: &TabList,
    renaming: &mut Option<ContainerRename>,
    drag: &mut DockDrag,
    actions: &mut Vec<UiAction>,
) -> Rect {
    let tab_count = tabs.tabs_in(container.id).count();
    let width = ui.available_width();
    let max_rect = Rect::from_min_size(ui.cursor().min, Vec2::new(width, FOLDER_HEIGHT));
    let editing_initial = renaming
        .as_ref()
        .is_some_and(|rename| rename.container_id == container.id);
    let row = ui.scope_builder(
        UiBuilder::new()
            .max_rect(max_rect)
            .layout(Layout::left_to_right(Align::Center))
            .sense(Sense::click_and_drag()),
        |ui| {
            ui.set_min_size(Vec2::new(width, FOLDER_HEIGHT));
            ui.spacing_mut().item_spacing.x = 4.0;
            let chevron = chevron_button(
                ui,
                container.collapsed,
                if container.collapsed {
                    "Розгорнути папку"
                } else {
                    "Згорнути папку"
                },
            );
            if chevron.clicked() {
                actions.push(UiAction::ToggleContainer(container.id));
            }

            let mut commit: Option<(u64, String)> = None;
            let mut cancel = false;
            let editing = renaming
                .as_ref()
                .is_some_and(|rename| rename.container_id == container.id);
            if editing {
                if let Some(rename) = renaming.as_mut() {
                    let edit = ui.add(
                        TextEdit::singleline(&mut rename.text)
                            .desired_width(112.0)
                            .font(FontId::proportional(13.0)),
                    );
                    if !rename.focus {
                        edit.request_focus();
                        rename.focus = true;
                    }
                    let enter = ui.input(|input| input.key_pressed(Key::Enter));
                    let escape = ui.input(|input| input.key_pressed(Key::Escape));
                    if escape {
                        cancel = true;
                    } else if enter || edit.lost_focus() {
                        commit = Some((rename.container_id, rename.text.trim().to_string()));
                    }
                }
            } else {
                let shown_name = truncate_with_ellipsis(&container.name, 20);
                ui.label(RichText::new(shown_name).size(13.0).color(theme::TEXT))
                    .on_hover_text(&container.name);
                count_pill(ui, tab_count);
            }

            if cancel {
                *renaming = None;
            }
            if let Some((container_id, text)) = commit {
                *renaming = None;
                if !text.is_empty() {
                    actions.push(UiAction::RenameContainer(container_id, text));
                }
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let plus = small_icon_button(ui, "Нова вкладка в цій папці");
                if plus.clicked() {
                    actions.push(UiAction::NewTabIn(container.id));
                }
            });
        },
    );

    let rect = row.response.rect;
    if row.response.drag_started() {
        drag.item = Some(DockDragItem::Container(container.id));
    } else if row.response.clicked() && !editing_initial && drag.item.is_none() {
        actions.push(UiAction::ToggleContainer(container.id));
    }
    row.response
        .context_menu(|ui| folder_menu(ui, container, tabs, renaming, actions));
    rect
}

fn folder_menu(
    ui: &mut Ui,
    container: &Container,
    tabs: &TabList,
    renaming: &mut Option<ContainerRename>,
    actions: &mut Vec<UiAction>,
) {
    ui.set_min_width(190.0);
    if ui.button("Нова вкладка").clicked() {
        actions.push(UiAction::NewTabIn(container.id));
        ui.close();
    }
    if ui.button("Перейменувати…").clicked() {
        *renaming = Some(ContainerRename {
            container_id: container.id,
            text: container.name.clone(),
            focus: false,
        });
        ui.close();
    }
    if tabs.containers().len() > 1 {
        ui.separator();
        if ui
            .button(RichText::new("Видалити папку").color(theme::DANGER))
            .clicked()
        {
            actions.push(UiAction::DeleteContainer(container.id));
            ui.close();
        }
    }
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
    containers: &[Container],
    is_active: bool,
    is_paused: bool,
    drag: &mut DockDrag,
    actions: &mut Vec<UiAction>,
) -> Rect {
    let full_title = tab_title(tab);
    let label = truncate_with_ellipsis(&full_title, 24);

    // Geometry: [strip][pad][dot][gap][title][gap][close][pad]
    let pad_left = 8.0;
    let dot = 6.0;
    let gap = 8.0;
    let close_w = 20.0;
    let pad_right = 4.0;
    let width = ui.available_width().max(40.0);
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, TAB_HEIGHT), Sense::click_and_drag());
    let response = response.on_hover_text(&full_title);

    // Hover follows the pointer over the tab rectangle (not `response.hovered()`),
    // so the highlight and the close button stay visible while the pointer is
    // over the close button itself.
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

    // Quiet colour-coded container strip on the left edge.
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

    // Title.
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
        egui::pos2(text_right, rect.bottom()),
    );
    painter
        .with_clip_rect(text_clip)
        .galley(text_pos, galley, text_color);

    // Close button ("×" drawn with two strokes so it is crisp at any DPI).
    // Shown on the active tab and on hover only, like Zen / modern browsers.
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

    if response.drag_started() {
        drag.item = Some(DockDragItem::Tab(tab.id));
    }

    // Clicks.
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

    // Tab lifecycle context menu (right click).
    response.context_menu(|ui| {
        ui.set_min_width(210.0);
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
        if containers.iter().any(|container| container.id != tab.container_id) {
            ui.menu_button("Перемістити до…", |ui| {
                for container in containers {
                    if container.id == tab.container_id {
                        continue;
                    }
                    if ui.button(&container.name).clicked() {
                        actions.push(UiAction::MoveTab(tab.id, container.id));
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
