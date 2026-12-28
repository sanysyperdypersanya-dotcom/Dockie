//! In-page dialogs: `alert()`, `confirm()`, `prompt()` and the option list
//! of a `<select>` element. Only one dialog per tab is shown at a time, and
//! only the dialog of the active tab is drawn.

use egui::{
    Align, Area, Button, Frame, Id, Key, Label, Layout, Modal, RichText, ScrollArea, TextEdit, Ui,
    Vec2,
};
use servo::{
    EmbedderControlId, SelectElement, SelectElementOption, SelectElementOptionOrOptgroup,
    SimpleDialog,
};

pub enum DialogKind {
    Simple {
        dialog: SimpleDialog,
        /// Text being edited in a `prompt()`; `None` for alert and confirm.
        input: Option<String>,
    },
    Select {
        select: SelectElement,
        /// Ids of the options that are currently selected.
        selected: Vec<usize>,
    },
}

pub struct DialogEntry {
    pub tab_id: u64,
    pub control_id: EmbedderControlId,
    /// Frame number at which the engine asked for the dialog. Enter/Escape
    /// are ignored for a frame or two so the keystroke that opened the dialog
    /// cannot answer it immediately.
    pub opened_frame: u64,
    /// False until the dialog has been drawn at least once.
    pub shown: bool,
    /// For `<select>` lists: true once the mouse button that opened the list
    /// has been released, so that the tail of that click cannot close it.
    pub armed: bool,
    pub kind: DialogKind,
}

/// Result of drawing a dialog: the entry to keep while the dialog is still
/// open, and — once the user has answered a `<select>` list — the chosen
/// option indices (the page is also told through the engine, but Servo 0.9.0
/// forgets the control after the focus-induced hide, so the app applies the
/// choice to the page itself as well).
pub struct Shown {
    pub entry: Option<DialogEntry>,
    pub select_choice: Option<Vec<usize>>,
}

/// Shows `entry`. Returns the entry back while the dialog is still open and
/// `None` once the user has answered (the answer has been sent to the page).
/// Dropping an entry without answering also dismisses the dialog in the page.
pub fn show(
    ctx: &egui::Context,
    entry: DialogEntry,
    page_rect: egui::Rect,
    pixels_per_point: f32,
) -> Shown {
    let DialogEntry {
        tab_id,
        control_id,
        opened_frame,
        shown,
        armed,
        kind,
    } = entry;
    match kind {
        DialogKind::Simple { dialog, input } => Shown {
            entry: show_simple(
                ctx,
                tab_id,
                control_id,
                opened_frame,
                shown,
                armed,
                dialog,
                input,
            ),
            select_choice: None,
        },
        DialogKind::Select { select, selected } => show_select(
            ctx,
            tab_id,
            control_id,
            opened_frame,
            shown,
            armed,
            select,
            selected,
            page_rect,
            pixels_per_point,
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn show_simple(
    ctx: &egui::Context,
    tab_id: u64,
    control_id: EmbedderControlId,
    opened_frame: u64,
    shown: bool,
    armed: bool,
    mut dialog: SimpleDialog,
    mut input: Option<String>,
) -> Option<DialogEntry> {
    // Enter/Escape are ignored for a frame or two: the keystroke that opened
    // the dialog (or one still queued in egui) must not answer it.
    let allow_keys = shown && armed;
    let message = dialog.message().to_string();
    let is_alert = matches!(dialog, SimpleDialog::Alert(_));
    // Some(true) = confirmed, Some(false) = cancelled / dismissed.
    let mut decision: Option<bool> = None;

    let modal = Modal::new(Id::new("dockie_modal")).show(ctx, |ui| {
        ui.set_min_width(300.0);
        ui.set_max_width(420.0);
        ui.add_space(2.0);
        ui.add(Label::new(RichText::new(&message).size(15.0)).wrap());
        if let Some(text) = input.as_mut() {
            ui.add_space(8.0);
            let edit = ui.add(
                TextEdit::singleline(text)
                    .id(Id::new("dockie_prompt_input"))
                    .desired_width(f32::INFINITY),
            );
            edit.request_focus();
        }
        ui.add_space(12.0);
        let (enter, escape) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add(Button::new("Гаразд").min_size(Vec2::new(84.0, 26.0)))
                .clicked()
            {
                decision = Some(true);
            }
            if !is_alert
                && ui
                    .add(Button::new("Скасувати").min_size(Vec2::new(96.0, 26.0)))
                    .clicked()
            {
                decision = Some(false);
            }
        });
        if decision.is_none() && allow_keys {
            if enter {
                decision = Some(true);
            } else if escape {
                decision = Some(false);
            }
        }
    });
    if decision.is_none() && modal.should_close() {
        decision = Some(false);
    }

    match decision {
        None => Some(DialogEntry {
            tab_id,
            control_id,
            opened_frame,
            shown: true,
            // The keyboard guard covers the first drawn frames; after that
            // Enter/Escape are live.
            armed: true,
            kind: DialogKind::Simple { dialog, input },
        }),
        Some(true) => {
            if let (SimpleDialog::Prompt(prompt), Some(text)) = (&mut dialog, input.as_deref()) {
                prompt.set_current_value(text);
            }
            dialog.confirm();
            None
        },
        Some(false) => {
            dialog.dismiss();
            None
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn show_select(
    ctx: &egui::Context,
    tab_id: u64,
    control_id: EmbedderControlId,
    opened_frame: u64,
    shown: bool,
    armed: bool,
    mut select: SelectElement,
    mut selected: Vec<usize>,
    page_rect: egui::Rect,
    pixels_per_point: f32,
) -> Shown {
    let position = select.position().to_f32();
    let min = page_rect.min
        + egui::vec2(
            position.min.x / pixels_per_point,
            position.min.y / pixels_per_point,
        );
    let max = page_rect.min
        + egui::vec2(
            position.max.x / pixels_per_point,
            position.max.y / pixels_per_point,
        );
    let anchor = egui::Rect::from_min_max(min, max);
    let min_width = anchor.width().max(160.0);
    let multiple = select.allow_select_multiple();
    let origin = egui::pos2(anchor.left(), anchor.bottom() + 2.0);
    // Rows of a list that fits on screen are laid out directly so the popup
    // sizes itself to its content; longer lists scroll inside a fixed height.
    let rows: usize = select
        .options()
        .iter()
        .map(|item| match item {
            SelectElementOptionOrOptgroup::Option(_) => 1,
            SelectElementOptionOrOptgroup::Optgroup { options, .. } => 1 + options.len(),
        })
        .sum();

    let mut close = false;

    let area = Area::new(Id::new("dockie_select"))
        .order(egui::Order::Foreground)
        .fixed_pos(origin)
        .constrain(true)
        .show(ctx, |ui| {
            Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_min_width(min_width);
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                let mut options_ui = |ui: &mut Ui| {
                    for item in select.options() {
                        match item {
                            SelectElementOptionOrOptgroup::Option(option) => {
                                if show_option(ui, option, &mut selected, false, multiple)
                                    && !multiple
                                {
                                    close = true;
                                }
                            },
                            SelectElementOptionOrOptgroup::Optgroup { label, options } => {
                                ui.add(Label::new(RichText::new(label).strong()));
                                for option in options {
                                    if show_option(ui, option, &mut selected, true, multiple)
                                        && !multiple
                                    {
                                        close = true;
                                    }
                                }
                            },
                        }
                    }
                };
                if rows > 10 {
                    ScrollArea::vertical()
                        .max_height(320.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| options_ui(ui));
                } else {
                    options_ui(ui);
                }
            });
        });

    // The click that opened the list may still be half-delivered: the page
    // sees the mouse-down first, the mouse-up arrives in a later frame. Until
    // the button has been released, clicks must not close the list.
    let popup_rect = area.response.rect;
    let (pointer, any_click, any_down, escape) = ctx.input(|i| {
        (
            i.pointer.interact_pos(),
            i.pointer.any_click(),
            i.pointer.any_down(),
            i.key_pressed(Key::Escape),
        )
    });
    if escape && shown {
        close = true;
    }
    if armed
        && any_click
        && pointer.is_some_and(|position| !popup_rect.contains(position))
    {
        close = true;
    }
    let armed = armed || !any_down;

    select.select(selected.clone());
    if close {
        select.submit();
        Shown {
            entry: None,
            select_choice: Some(selected),
        }
    } else {
        Shown {
            entry: Some(DialogEntry {
                tab_id,
                control_id,
                opened_frame,
                shown: true,
                armed,
                kind: DialogKind::Select { select, selected },
            }),
            select_choice: None,
        }
    }
}

/// Draws one option row. Returns true when the option was clicked (and is not
/// disabled); `selected` is updated accordingly.
fn show_option(
    ui: &mut Ui,
    option: &SelectElementOption,
    selected: &mut Vec<usize>,
    in_group: bool,
    multiple: bool,
) -> bool {
    let is_selected = selected.contains(&option.id);
    let label_text = if in_group {
        format!("   {}", option.label)
    } else {
        option.label.clone()
    };
    let label = if option.is_disabled {
        RichText::new(label_text).strikethrough()
    } else {
        RichText::new(label_text)
    };
    let response = ui
        .allocate_ui_with_layout(
            [ui.available_width(), 0.0].into(),
            Layout::top_down_justified(Align::LEFT),
            |ui| ui.selectable_label(is_selected, label),
        )
        .inner;
    let clicked = response.clicked() && !option.is_disabled;
    if clicked {
        if multiple {
            if let Some(position) = selected.iter().position(|id| *id == option.id) {
                selected.remove(position);
            } else {
                selected.push(option.id);
            }
        } else {
            selected.clear();
            selected.push(option.id);
        }
    }
    if response.hovered() && option.is_disabled {
        ui.ctx().set_cursor_icon(egui::CursorIcon::NotAllowed);
    }
    clicked
}

/// Builds a dialog entry from the embedder control Servo asked to show.
/// Returns `None` for controls the browser does not present (they are simply
/// dropped, which makes the engine treat them as dismissed).
pub fn entry_from_control(
    tab_id: u64,
    opened_frame: u64,
    control: servo::EmbedderControl,
) -> Option<DialogEntry> {
    let control_id = control.id();
    match control {
        servo::EmbedderControl::SimpleDialog(dialog) => {
            let input = match &dialog {
                SimpleDialog::Prompt(prompt) => Some(prompt.current_value().to_string()),
                _ => None,
            };
            Some(DialogEntry {
                tab_id,
                control_id,
                opened_frame,
                shown: false,
                armed: false,
                kind: DialogKind::Simple { dialog, input },
            })
        },
        servo::EmbedderControl::SelectElement(select) => {
            let selected = select.selected_options();
            Some(DialogEntry {
                tab_id,
                control_id,
                opened_frame,
                shown: false,
                armed: false,
                kind: DialogKind::Select { select, selected },
            })
        },
        _ => None,
    }
}
