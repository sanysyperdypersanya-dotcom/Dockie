//! egui views drawn around the page: the top toolbar (address bar with
//! suggestions) and the bottom tab strip.

pub mod dialogs;

use egui::scroll_area::ScrollBarVisibility;
use egui::text::{CCursor, CCursorRange};
use egui::text_edit::TextEditState;
use egui::{
    Align, Area, Button, Color32, Frame, Id, Key, Layout, Margin, Order, Panel, Rect, RichText,
    ScrollArea, TextEdit, Ui, Vec2,
};
use dockie::address_input::{self, Suggestion};
use dockie::bookmarks::Bookmarks;
use dockie::history::History;
use dockie::tabs::TabList;

pub const TOOLBAR_HEIGHT: f32 = 44.0;
pub const TABS_HEIGHT: f32 = 36.0;
pub const ADDRESS_ID: &str = "dockie_address_bar";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputMode {
    /// Keyboard and mouse go to the web page.
    Page,
    /// The address bar is being edited.
    Address,
}

pub struct UiState {
    pub address_text: String,
    /// The tab URL the address bar was last synchronised with. When the tab
    /// URL moves away from it (navigation, redirect) and the bar is not being
    /// edited, the bar follows.
    pub synced_url: String,
    /// True while the address bar content belongs to the user and must not be
    /// overwritten by page URL changes.
    pub address_dirty: bool,
    /// Set when the address bar was left without navigating: put the page
    /// URL back into it.
    pub revert_address: bool,
    pub suggestions: Vec<Suggestion>,
    pub suggestion_index: Option<usize>,
    pub input_mode: InputMode,
    /// Set by Ctrl+L: the next frame gives keyboard focus to the address bar.
    pub focus_address: bool,
    /// Whether the suggestions popup was visible in the last drawn frame.
    pub suggestions_open: bool,
    /// Page area in egui points, as laid out in the last drawn frame.
    pub page_rect: Rect,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            address_text: String::new(),
            synced_url: String::new(),
            address_dirty: false,
            revert_address: false,
            suggestions: Vec::new(),
            suggestion_index: None,
            input_mode: InputMode::Page,
            focus_address: false,
            suggestions_open: false,
            page_rect: Rect::NOTHING,
        }
    }
}

/// Something the user asked for in the browser chrome. The app applies these
/// after the frame has been drawn.
#[derive(Debug)]
pub enum UiAction {
    Back,
    Forward,
    Reload,
    Navigate(String),
    ActivateTab(u64),
    CloseTab(u64),
    NewTab,
    ToggleBookmark,
    /// Put keyboard focus back on the page (the address bar was left empty-handed).
    FocusPage,
}

pub fn truncate_with_ellipsis(input: &str, max_chars: usize) -> String {
    if input.chars().count() > max_chars {
        let truncated: String = input.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{truncated}…")
    } else {
        input.to_string()
    }
}

fn toolbar_button(text: &str) -> Button<'_> {
    Button::new(text)
        .frame(false)
        .min_size(Vec2::splat(30.0))
}

/// Draws the top toolbar and the suggestions popup. Returns true when the
/// popup is on screen (so clicks on the page below it must be swallowed).
#[allow(clippy::too_many_arguments)]
pub fn toolbar(
    ui: &mut Ui,
    state: &mut UiState,
    can_go_back: bool,
    can_go_forward: bool,
    bookmarked: bool,
    can_bookmark: bool,
    bookmarks: &Bookmarks,
    history: &History,
    search_url: &str,
    actions: &mut Vec<UiAction>,
) -> bool {
    let fill = ui.visuals().panel_fill;
    let frame = Frame::new()
        .fill(fill)
        .inner_margin(Margin::symmetric(8, 6));
    let mut popup_open = false;

    Panel::top("dockie_toolbar")
        .exact_size(TOOLBAR_HEIGHT)
        .frame(frame)
        .show_inside(ui, |ui| {
            ui.allocate_ui_with_layout(
                ui.available_size(),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;

                    let back = ui
                        .add_enabled(can_go_back, toolbar_button("←"))
                        .on_hover_text("Назад (Alt+←)");
                    if back.clicked() {
                        actions.push(UiAction::Back);
                    }
                    let forward = ui
                        .add_enabled(can_go_forward, toolbar_button("→"))
                        .on_hover_text("Вперед (Alt+→)");
                    if forward.clicked() {
                        actions.push(UiAction::Forward);
                    }
                    let reload = ui
                        .add(toolbar_button("↻"))
                        .on_hover_text("Оновити (F5)");
                    if reload.clicked() {
                        actions.push(UiAction::Reload);
                    }

                    let star_width = 34.0;
                    let edit_width = (ui.available_width() - star_width - 6.0).max(80.0);
                    let address_id = Id::new(ADDRESS_ID);
                    let edit = TextEdit::singleline(&mut state.address_text)
                        .id(address_id)
                        .hint_text("Пошук або адреса")
                        .desired_width(edit_width)
                        .margin(Margin::symmetric(8, 6));
                    let response = ui.add(edit);

                    if state.focus_address {
                        state.focus_address = false;
                        response.request_focus();
                    }
                    if response.gained_focus() {
                        if let Some(mut text_state) = TextEditState::load(ui.ctx(), address_id) {
                            let chars = state.address_text.chars().count();
                            text_state.cursor.set_char_range(Some(CCursorRange::two(
                                CCursor::new(0),
                                CCursor::new(chars),
                            )));
                            text_state.store(ui.ctx(), address_id);
                        }
                        state.input_mode = InputMode::Address;
                        state.address_dirty = true;
                        state.suggestions = address_input::suggestions(
                            &state.address_text,
                            bookmarks.items(),
                            history.entries(),
                            8,
                        );
                        state.suggestion_index = None;
                    }
                    if response.changed() {
                        state.address_dirty = true;
                        state.suggestions = address_input::suggestions(
                            &state.address_text,
                            bookmarks.items(),
                            history.entries(),
                            8,
                        );
                        state.suggestion_index = None;
                    }

                    let star_text = if bookmarked { "★" } else { "☆" };
                    let star = ui.add_enabled(
                        can_bookmark,
                        Button::new(star_text)
                            .frame(false)
                            .min_size(Vec2::splat(28.0)),
                    );
                    let star = if bookmarked {
                        star.on_hover_text("Прибрати із закладок (Ctrl+D)")
                    } else {
                        star.on_hover_text("Додати до закладок (Ctrl+D)")
                    };
                    if star.clicked() {
                        actions.push(UiAction::ToggleBookmark);
                    }

                    // Keys while the address bar is being edited.
                    let (enter, down, up, escape) = ui.input(|i| {
                        (
                            i.key_pressed(Key::Enter),
                            i.key_pressed(Key::ArrowDown),
                            i.key_pressed(Key::ArrowUp),
                            i.key_pressed(Key::Escape),
                        )
                    });
                    let lost = response.lost_focus();
                    let had_focus = response.has_focus() || lost;
                    if state.input_mode == InputMode::Address && had_focus {
                        if down && !state.suggestions.is_empty() {
                            state.suggestion_index = Some(match state.suggestion_index {
                                None => 0,
                                Some(i) => (i + 1).min(state.suggestions.len() - 1),
                            });
                        }
                        if up && !state.suggestions.is_empty() {
                            state.suggestion_index = Some(match state.suggestion_index {
                                None => state.suggestions.len() - 1,
                                Some(0) => 0,
                                Some(i) => i - 1,
                            });
                        }
                        if escape {
                            state.input_mode = InputMode::Page;
                            state.address_dirty = false;
                            state.revert_address = true;
                            state.suggestions.clear();
                            state.suggestion_index = None;
                            ui.ctx().memory_mut(|memory| memory.stop_text_input());
                            actions.push(UiAction::FocusPage);
                        } else if enter {
                            let chosen = state
                                .suggestion_index
                                .and_then(|i| state.suggestions.get(i))
                                .map(|suggestion| suggestion.url.clone());
                            let url = chosen
                                .unwrap_or_else(|| address_input::resolve(&state.address_text, search_url));
                            if !url.is_empty() {
                                state.input_mode = InputMode::Page;
                                state.address_dirty = false;
                                state.suggestions.clear();
                                state.suggestion_index = None;
                                ui.ctx().memory_mut(|memory| memory.stop_text_input());
                                actions.push(UiAction::Navigate(url));
                            }
                        } else if lost {
                            // Focus left the address bar without navigating:
                            // the bar reverts to the page URL on the next frame.
                            state.input_mode = InputMode::Page;
                            state.address_dirty = false;
                            state.revert_address = true;
                            state.suggestions.clear();
                            state.suggestion_index = None;
                            actions.push(UiAction::FocusPage);
                        }
                    }

                    // Suggestions popup under the address bar.
                    if state.input_mode == InputMode::Address
                        && state.address_dirty
                        && !state.suggestions.is_empty()
                    {
                        popup_open = true;
                        let width = response.rect.width().max(360.0);
                        let mut clicked: Option<String> = None;
                        Area::new(Id::new("dockie_suggestions"))
                            .order(Order::Foreground)
                            .fixed_pos(egui::pos2(
                                response.rect.left(),
                                response.rect.bottom() + 3.0,
                            ))
                            .constrain(true)
                            .show(ui.ctx(), |ui| {
                                Frame::popup(ui.style()).show(ui, |ui| {
                                    ui.set_min_width(width);
                                    ui.set_max_width(width);
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    for (i, suggestion) in state.suggestions.iter().enumerate() {
                                        let selected = state.suggestion_index == Some(i);
                                        let title = if suggestion.title.is_empty() {
                                            suggestion.url.as_str()
                                        } else {
                                            suggestion.title.as_str()
                                        };
                                        let text = format!(
                                            "{}  —  {}",
                                            truncate_with_ellipsis(title, 46),
                                            truncate_with_ellipsis(&suggestion.url, 56)
                                        );
                                        let row =
                                            ui.selectable_label(selected, RichText::new(text));
                                        if row.clicked() {
                                            clicked = Some(suggestion.url.clone());
                                        }
                                    }
                                });
                            });
                        if let Some(url) = clicked {
                            state.input_mode = InputMode::Page;
                            state.address_dirty = false;
                            state.suggestions.clear();
                            state.suggestion_index = None;
                            ui.ctx().memory_mut(|memory| memory.stop_text_input());
                            actions.push(UiAction::Navigate(url));
                            popup_open = false;
                        }
                    }
                },
            );
        });

    popup_open
}

/// Draws the bottom tab strip: one button per tab, a close cross and "+".
pub fn tab_strip(ui: &mut Ui, tabs: &TabList, active: Option<u64>, actions: &mut Vec<UiAction>) {
    let fill = if ui.visuals().dark_mode {
        Color32::from_gray(34)
    } else {
        Color32::from_gray(226)
    };
    let frame = Frame::new()
        .fill(fill)
        .inner_margin(Margin::symmetric(6, 4));

    Panel::bottom("dockie_tabs")
        .exact_size(TABS_HEIGHT)
        .frame(frame)
        .show_inside(ui, |ui| {
            ui.allocate_ui_with_layout(
                ui.available_size(),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let plus_width = 34.0;
                    let scroll_width = (ui.available_width() - plus_width).max(40.0);
                    ScrollArea::horizontal()
                        .id_salt("dockie_tab_scroll")
                        .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
                        .max_width(scroll_width)
                        .max_height(TABS_HEIGHT - 6.0)
                        .auto_shrink([true, true])
                        .show(ui, |ui| {
                            ui.horizontal_centered(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                for tab in tabs.tabs() {
                                    let is_active = Some(tab.id) == active;
                                    let title = if !tab.title.is_empty() {
                                        tab.title.clone()
                                    } else if !tab.url.is_empty() {
                                        tab.url.clone()
                                    } else {
                                        "Нова вкладка".to_string()
                                    };
                                    let label = truncate_with_ellipsis(&title, 26);
                                    let tab_button = ui
                                        .add(Button::selectable(is_active, label))
                                        .on_hover_text(&title);
                                    if tab_button.clicked() {
                                        actions.push(UiAction::ActivateTab(tab.id));
                                    }
                                    if tab_button.middle_clicked() {
                                        actions.push(UiAction::CloseTab(tab.id));
                                    }
                                    let close = ui
                                        .add(Button::new("×").frame(false).small())
                                        .on_hover_text("Закрити вкладку (Ctrl+W)");
                                    if close.clicked() || close.middle_clicked() {
                                        actions.push(UiAction::CloseTab(tab.id));
                                    }
                                    ui.add_space(4.0);
                                }
                            });
                        });
                    let plus = ui
                        .add(
                            Button::new("+")
                                .frame(false)
                                .min_size(Vec2::splat(28.0)),
                        )
                        .on_hover_text("Нова вкладка (Ctrl+T)");
                    if plus.clicked() {
                        actions.push(UiAction::NewTab);
                    }
                },
            );
        });
}
