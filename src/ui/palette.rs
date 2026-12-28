//! Command palette (`Ctrl+K`): a lightweight terminal-style prompt that runs
//! simple Docker-flavoured commands (`run`, `restart`, `rm`, `new`, `pause`,
//! `resume`, `history`, `settings`, `volume`).

use egui::{
    Align, Area, Color32, CornerRadius, FontId, Frame, Id, Key, Layout, Margin, Order, RichText,
    Stroke, TextEdit, Vec2,
};
use dockie::address_input;
use dockie::command::{self, Command};

use super::{theme, UiAction};

#[derive(Default)]
pub struct PaletteState {
    pub open: bool,
    pub input: String,
    pub error: Option<String>,
    /// Set when the palette opens: the next frame gives focus to the prompt.
    pub focus_requested: bool,
}

/// Position of the palette: horizontally centred and just below the page
/// area (which already excludes the top tab strip and the address toolbar).
pub(crate) fn palette_position(screen: egui::Rect, width: f32, page_top: f32) -> egui::Pos2 {
    egui::pos2(screen.center().x - width / 2.0, page_top + 16.0)
}

/// Draws the palette when it is open. Pushes `UiAction::PaletteCommand` when a
/// command is confirmed and `UiAction::ClosePalette` when the palette closes.
pub fn command_palette(
    ctx: &egui::Context,
    palette: &mut PaletteState,
    search_url: &str,
    page_top: f32,
    actions: &mut Vec<UiAction>,
) {
    if !palette.open {
        return;
    }
    let screen = ctx.content_rect();
    let width = (screen.width() - 40.0).clamp(320.0, 600.0);
    let position = palette_position(screen, width, page_top);
    let mut close = false;
    let mut input_response: Option<egui::Response> = None;

    let frame = Frame::new()
        .fill(theme::SURFACE)
        .stroke(Stroke::new(1.0_f32, theme::BORDER))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(16))
        .shadow(egui::Shadow {
            offset: [0, 12],
            blur: 32,
            spread: 0,
            color: Color32::from_black_alpha(120),
        });

    let area = Area::new(Id::new("dockie_palette"))
        .order(Order::Foreground)
        .fixed_pos(position)
        .constrain(true)
        .show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.set_width(width - 32.0);
                ui.spacing_mut().item_spacing.y = 6.0;

                // Prompt line: `>` + monospace input.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(
                        RichText::new(">")
                            .font(FontId::monospace(15.0))
                            .color(theme::ACCENT),
                    );
                    let edit = TextEdit::singleline(&mut palette.input)
                        .id(Id::new("dockie_palette_input"))
                        .frame(Frame::NONE)
                        .desired_width(f32::INFINITY)
                        .font(FontId::monospace(15.0))
                        .text_color(theme::TEXT)
                        .hint_text(
                            RichText::new("run <адреса або запит> · restart · rm · history · settings")
                                .font(FontId::monospace(13.5))
                                .color(theme::MUTED),
                        );
                    let response = ui.add(edit);
                    // Editing the line clears a hint from the previous Enter.
                    if response.changed() {
                        palette.error = None;
                    }
                    if palette.focus_requested {
                        palette.focus_requested = false;
                        response.request_focus();
                    }
                    input_response = Some(response);
                    if ui.input(|i| i.key_pressed(Key::Enter)) {
                        let text = palette.input.trim().to_string();
                        if !text.is_empty() {
                            match command::parse(&text) {
                                Ok(command) => {
                                    palette.input.clear();
                                    palette.error = None;
                                    actions.push(UiAction::PaletteCommand(command));
                                    close = true;
                                },
                                Err(message) => {
                                    palette.error = Some(message);
                                },
                            }
                        }
                    }
                });

                // Thin divider.
                let (divider, _) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), 1.0),
                    egui::Sense::hover(),
                );
                ui.painter().rect_filled(divider, 0.0, theme::BORDER);
                ui.add_space(4.0);

                // Status line: an error, a live preview, or the command legend.
                let trimmed = palette.input.trim();
                if let Some(error) = palette.error.clone() {
                    ui.label(RichText::new(error).color(theme::DANGER).size(12.5));
                } else if !trimmed.is_empty() {
                    if let Ok(command) = command::parse(trimmed) {
                        ui.label(
                            RichText::new(format!("→ {}", describe(&command, search_url)))
                                .color(theme::ACCENT)
                                .size(12.5),
                        );
                    }
                }

                for (usage, description) in command::usage() {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        let color = if palette.error.is_some() {
                            theme::MUTED
                        } else {
                            theme::TEXT
                        };
                        ui.allocate_ui_with_layout(
                            Vec2::new(196.0, 16.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.label(
                                    RichText::new(*usage)
                                        .font(FontId::monospace(12.0))
                                        .color(color),
                                );
                            },
                        );
                        ui.label(RichText::new(*description).color(theme::MUTED).size(12.0));
                    });
                }
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Enter — виконати · Esc — закрити")
                        .color(theme::MUTED)
                        .size(11.0),
                );
            });
        });

    // Esc or a click outside the palette closes it.
    let escape = ctx.input(|i| i.key_pressed(Key::Escape));
    let (any_click, pointer) = ctx.input(|i| (i.pointer.any_click(), i.pointer.interact_pos()));
    let clicked_outside = any_click && pointer.is_some_and(|p| !area.response.rect.contains(p));
    if escape || clicked_outside {
        close = true;
    }
    if close {
        palette.open = false;
        palette.error = None;
        actions.push(UiAction::ClosePalette);
    } else if let Some(response) = input_response {
        // The palette is modal: clicking inside it (for instance on the hint
        // text) must never leave the terminal prompt without keyboard focus.
        if !response.has_focus() {
            response.request_focus();
        }
    }
}

fn describe(command: &Command, search_url: &str) -> String {
    match command {
        Command::Run(query) => format!(
            "нова вкладка → {}",
            address_input::resolve(query, search_url)
        ),
        Command::Restart => "перезапустити активну вкладку і скинути кеш".to_string(),
        Command::Remove => "закрити активну вкладку".to_string(),
        Command::New => "нова порожня вкладка".to_string(),
        Command::Volume => "відкрити теку локальних даних у провіднику".to_string(),
        Command::History => "відкрити локальну історію".to_string(),
        Command::Settings => "відкрити налаштування браузера".to_string(),
        Command::Pause => "призупинити активну вкладку".to_string(),
        Command::Resume => "продовжити активну вкладку".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_position_anchors_below_page_top() {
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1200.0, 800.0));
        let pos = palette_position(screen, 600.0, 92.0);
        assert_eq!(pos, egui::pos2(300.0, 108.0));
    }
}
