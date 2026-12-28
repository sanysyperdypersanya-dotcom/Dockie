//! The left "Ship" sidebar: container folders holding tabs. Every tab keeps
//! a quiet colour-coded accent strip and status dot (green = running,
//! amber = paused). Right-click opens the tab or folder menu.

use std::collections::HashSet;

use egui::scroll_area::ScrollBarVisibility;
use egui::{
    Align, Button, Color32, CornerRadius, FontId, Frame, Key, Layout, Margin, Panel, Rect,
    RichText, Response, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, Vec2,
};
use dockie::tabs::{Container, TabEntry, TabList};

use super::{theme, truncate_with_ellipsis, ContainerRename, UiAction};

pub const SIDEBAR_WIDTH: f32 = 248.0;
const TAB_HEIGHT: f32 = 32.0;
const FOLDER_HEIGHT: f32 = 32.0;
const TAB_RADIUS: u8 = 8;

/// Draws the left sidebar: the root `Ship` folder, its container folders and
/// the tabs inside each expanded folder.
pub fn tab_strip(
    ui: &mut Ui,
    tabs: &TabList,
    active: Option<u64>,
    paused: &HashSet<u64>,
    renaming: &mut Option<ContainerRename>,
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
                    let add = ui
                        .add(
                            Button::new(
                                RichText::new("+ папка")
                                    .size(12.0)
                                    .color(theme::SECONDARY),
                            )
                            .frame(false),
                        )
                        .on_hover_text("Нова папка");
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
                    if tabs.containers().is_empty() {
                        ui.label(
                            RichText::new("Папок ще немає")
                                .size(12.0)
                                .color(theme::MUTED),
                        );
                    }
                    for container in tabs.containers() {
                        folder_row(ui, container, tabs, renaming, actions);
                        if !container.collapsed {
                            ui.indent(("dockie_folder", container.id), |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                let mut count = 0;
                                for tab in tabs.tabs_in(container.id) {
                                    count += 1;
                                    container_tab(
                                        ui,
                                        tab,
                                        tabs.containers(),
                                        active == Some(tab.id),
                                        paused.contains(&tab.id),
                                        actions,
                                    );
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
                    }
                });
        });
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
    actions: &mut Vec<UiAction>,
) {
    let tab_count = tabs.tabs_in(container.id).count();
    let width = ui.available_width();
    let max_rect = Rect::from_min_size(ui.cursor().min, Vec2::new(width, FOLDER_HEIGHT));
    let row = ui.scope_builder(
        UiBuilder::new()
            .max_rect(max_rect)
            .layout(Layout::left_to_right(Align::Center))
            .sense(Sense::click()),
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
                let name = ui
                    .add(
                        Button::new(RichText::new(shown_name).size(13.0).color(theme::TEXT))
                            .frame(false),
                    )
                    .on_hover_text(&container.name);
                if name.clicked() {
                    actions.push(UiAction::ToggleContainer(container.id));
                }
                name.context_menu(|ui| folder_menu(ui, container, tabs, renaming, actions));
                ui.label(
                    RichText::new(tab_count.to_string())
                        .font(FontId::monospace(11.0))
                        .color(theme::MUTED),
                );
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

    row.response
        .context_menu(|ui| folder_menu(ui, container, tabs, renaming, actions));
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
    actions: &mut Vec<UiAction>,
) {
    let full_title = tab_title(tab);
    let label = truncate_with_ellipsis(&full_title, 24);
    let text_color = if is_paused {
        theme::MUTED
    } else if is_active {
        theme::TEXT
    } else {
        theme::SECONDARY
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label, FontId::proportional(13.0), text_color);

    // Geometry: [strip][pad][dot][gap][title][gap][close][pad]
    let pad_left = 8.0;
    let dot = 6.0;
    let gap = 8.0;
    let close_w = 20.0;
    let pad_right = 4.0;
    let width = ui.available_width().max(40.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, TAB_HEIGHT), Sense::click());
    let response = response.on_hover_text(&full_title);

    let painter = ui.painter();
    let rounding = CornerRadius::same(TAB_RADIUS);

    let bg = if is_active {
        theme::SURFACE_HI
    } else if response.hovered() {
        theme::SURFACE
    } else {
        Color32::TRANSPARENT
    };
    let border = if is_active {
        theme::BORDER_STRONG
    } else if response.hovered() {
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
}
