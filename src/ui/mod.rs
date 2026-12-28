//! egui views drawn around the page: the top toolbar (address bar with
//! suggestions, command palette button), the left "Ship" sidebar of container
//! folders (`dock.rs`), the command palette (`palette.rs`) and in-page dialogs.

pub mod dialogs;
pub mod dock;
pub mod pages;
pub mod palette;
pub mod tab_bar;
pub mod theme;

use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use egui::text_edit::TextEditState;
use egui::{
    Align, Align2, Area, Button, Color32, CornerRadius, FontId, Frame, Id, Key, LayerId, Layout,
    Margin, Order, Panel, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind, TextEdit,
    Ui, Vec2,
};
use dockie::address_input::{self, Suggestion};
use dockie::bookmarks::Bookmarks;
use dockie::command::Command;
use dockie::history::History;
use dockie::tabs::TabList;

pub use dock::show_sidebar;
pub use palette::PaletteState;

pub const TOOLBAR_HEIGHT: f32 = 52.0;
pub const ADDRESS_ID: &str = "dockie_address_bar";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputMode {
    /// Keyboard and mouse go to the web page.
    Page,
    /// The address bar is being edited.
    Address,
}

#[derive(Clone, Debug)]
pub struct ContainerRename {
    pub container_id: u64,
    pub text: String,
    pub focus: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockDragItem {
    OpenTab(u64),
    StoredTab(u64),
    Container(u64),
}

#[derive(Clone, Debug, Default)]
pub struct DockDrag {
    pub item: Option<DockDragItem>,
}

/// Data shown by the toolbar shield popup and the ad-block settings card.
#[derive(Clone, Debug, Default)]
pub struct ShieldUi {
    pub enabled: bool,
    pub blocked_page: u64,
    pub blocked_total: u64,
    pub rule_count: usize,
    pub warning: Option<String>,
    pub site: String,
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
    /// The command palette (Ctrl+K).
    pub palette: PaletteState,
    /// Page area in egui points, as laid out in the last drawn frame.
    pub page_rect: Rect,
    /// Folder being renamed inline in the sidebar.
    pub renaming_container: Option<ContainerRename>,
    /// Tab or folder currently being dragged.
    pub dock_drag: DockDrag,
    /// Whether the toolbar shield popup is open.
    pub shield_open: bool,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            renaming_container: None,
            dock_drag: DockDrag::default(),
            shield_open: false,
            address_text: String::new(),
            synced_url: String::new(),
            address_dirty: false,
            revert_address: false,
            suggestions: Vec::new(),
            suggestion_index: None,
            input_mode: InputMode::Page,
            focus_address: false,
            suggestions_open: false,
            palette: PaletteState::default(),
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
    /// Open a new tab (start page) at the end of the top tab strip.
    NewTab,
    /// Create a new empty container folder under Ship.
    NewContainer,
    RenameContainer(u64, String),
    DeleteContainer(u64),
    ToggleContainer(u64),
    /// Open a stored tab at a position in the top strip (`usize::MAX` = end).
    OpenStored(u64, usize),
    /// Remove a tab from its container shelf.
    DeleteStoredTab(u64),
    /// Move an open tab into a container at a position (`usize::MAX` = end).
    StoreTab(u64, u64, usize),
    /// Move the active open tab into the end of a container.
    SaveActiveTabTo(u64),
    /// Move a stored tab to another container at a position.
    MoveStoredTab(u64, u64, usize),
    /// Drag-and-drop: reorder an open tab in the top strip.
    MoveOpenTab(u64, usize),
    /// Drag-and-drop: move a folder to a specific index under Ship.
    MoveContainer(u64, usize),
    ToggleBookmark,
    /// Put keyboard focus back on the page (the address bar was left empty-handed).
    FocusPage,
    /// Container lifecycle actions from the dock context menu.
    PauseTab(u64),
    ResumeTab(u64),
    RestartTab(u64),
    DuplicateTab(u64),
    /// Open/close the terminal-style command palette.
    OpenPalette,
    ClosePalette,
    /// A command confirmed in the palette.
    PaletteCommand(Command),
    /// Collapse or show the Ship sidebar.
    ToggleSidebar,
    /// Open a fresh tab with a built-in local page (history / settings).
    OpenInternal(pages::InternalPage),
    /// Open the local data directory in the OS file manager.
    OpenDataDir,
    /// Settings changes (saved to prefs.json right away).
    SetSearchUrl(String),
    SetRestoreSession(bool),
    SetSaveHistory(bool),
    SetMultiprocess(bool),
    SetAdblockEnabled(bool),
    /// Open the local filters.txt in the default editor; reload it.
    OpenFiltersFile,
    ReloadFilters,
    /// History actions from the History/Settings pages.
    ClearHistory,
    OpenHistoryFile,
}

pub fn truncate_with_ellipsis(input: &str, max_chars: usize) -> String {
    if input.chars().count() > max_chars {
        let truncated: String = input.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{truncated}…")
    } else {
        input.to_string()
    }
}

fn drag_label(title: &str, url: &str) -> String {
    if !title.is_empty() {
        title.to_string()
    } else if !url.is_empty() {
        url.to_string()
    } else {
        "Нова вкладка".to_string()
    }
}

/// Draws the small chip that follows the pointer while a tab or folder is
/// being dragged.
pub(crate) fn draw_drag_ghost(
    ui: &Ui,
    tabs: &TabList,
    item: DockDragItem,
    pointer: egui::Pos2,
) {
    let (label, accent) = match item {
        DockDragItem::OpenTab(tab_id) => {
            let title = tabs
                .get(tab_id)
                .map(|tab| drag_label(&tab.title, &tab.url))
                .unwrap_or_default();
            (
                truncate_with_ellipsis(&title, 22),
                theme::container_accent(tab_id),
            )
        },
        DockDragItem::StoredTab(tab_id) => {
            let title = tabs
                .stored_tab(tab_id)
                .map(|tab| drag_label(&tab.title, &tab.url))
                .unwrap_or_default();
            (
                truncate_with_ellipsis(&title, 22),
                theme::container_accent(tab_id),
            )
        },
        DockDragItem::Container(container_id) => {
            let name = tabs
                .container(container_id)
                .map(|container| container.name.clone())
                .unwrap_or_default();
            (truncate_with_ellipsis(&name, 22), theme::ACCENT)
        },
    };
    let painter = ui.ctx().layer_painter(LayerId::new(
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

#[derive(Clone, Copy)]
enum ToolbarIcon {
    Sidebar,
    Back,
    Forward,
    Reload,
    Shield,
    Star(bool),
    Terminal,
    Menu,
}

fn toolbar_icon_button(
    ui: &mut Ui,
    enabled: bool,
    active: bool,
    hint: &str,
    icon: ToolbarIcon,
) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(32.0), sense);
    let painter = ui.painter().clone();
    let hovered = enabled && response.hovered();
    if hovered {
        painter.rect_filled(rect, CornerRadius::same(8), theme::SURFACE_HI);
    }
    if active {
        painter.rect_filled(rect, CornerRadius::same(8), theme::SURFACE);
    }
    let color = if !enabled {
        theme::MUTED.gamma_multiply(0.45)
    } else if active || hovered {
        theme::TEXT
    } else {
        theme::SECONDARY
    };
    let center = rect.center();
    let stroke = Stroke::new(1.5_f32, color);
    let point = |dx: f32, dy: f32| center + Vec2::new(dx, dy);
    match icon {
        ToolbarIcon::Back => {
            painter.line_segment([point(6.0, 0.0), point(-6.0, 0.0)], stroke);
            painter.line_segment([point(-2.0, -4.5), point(-6.0, 0.0)], stroke);
            painter.line_segment([point(-2.0, 4.5), point(-6.0, 0.0)], stroke);
        },
        ToolbarIcon::Forward => {
            painter.line_segment([point(-6.0, 0.0), point(6.0, 0.0)], stroke);
            painter.line_segment([point(2.0, -4.5), point(6.0, 0.0)], stroke);
            painter.line_segment([point(2.0, 4.5), point(6.0, 0.0)], stroke);
        },
        ToolbarIcon::Reload => {
            let start_angle = -0.7_f32;
            let sweep = 5.2_f32;
            let radius = 5.5_f32;
            let mut points = Vec::with_capacity(21);
            for i in 0..=20 {
                let angle = start_angle + sweep * i as f32 / 20.0;
                points.push(center + Vec2::new(angle.cos() * radius, angle.sin() * radius));
            }
            painter.add(Shape::line(points, stroke));
            let start = center + Vec2::new(start_angle.cos() * radius, start_angle.sin() * radius);
            let tangent = Vec2::new(-start_angle.sin(), start_angle.cos());
            let normal = Vec2::new(-tangent.y, tangent.x);
            let wing = start - tangent * 4.0;
            painter.line_segment([start, wing + normal * 2.4], stroke);
            painter.line_segment([start, wing - normal * 2.4], stroke);
        },
        ToolbarIcon::Shield => {
            let points = vec![
                point(0.0, -7.0),
                point(6.0, -4.8),
                point(6.0, 0.8),
                point(4.2, 4.4),
                point(0.0, 7.0),
                point(-4.2, 4.4),
                point(-6.0, 0.8),
                point(-6.0, -4.8),
            ];
            painter.add(Shape::closed_line(points, Stroke::new(1.4_f32, color)));
            painter.line_segment([point(-2.3, 0.0), point(-0.6, 1.8)], stroke);
            painter.line_segment([point(-0.6, 1.8), point(2.7, -1.6)], stroke);
        },
        ToolbarIcon::Star(filled) => {
            let mut points = Vec::with_capacity(10);
            for i in 0..10 {
                let angle = (-90.0 + i as f32 * 36.0).to_radians();
                let radius = if i % 2 == 0 { 6.4 } else { 2.8 };
                points.push(center + Vec2::new(angle.cos() * radius, angle.sin() * radius));
            }
            if filled {
                for i in 0..10 {
                    let next = (i + 1) % 10;
                    painter.add(Shape::convex_polygon(
                        vec![center, points[i], points[next]],
                        color,
                        Stroke::NONE,
                    ));
                }
            } else {
                painter.add(Shape::closed_line(points, Stroke::new(1.4_f32, color)));
            }
        },
        ToolbarIcon::Terminal => {
            painter.text(
                center,
                Align2::CENTER_CENTER,
                ">_",
                FontId::monospace(12.5),
                color,
            );
        },
        ToolbarIcon::Sidebar => {
            let outline = Rect::from_center_size(center, Vec2::new(14.0, 12.0));
            painter.rect_stroke(
                outline,
                CornerRadius::same(3),
                Stroke::new(1.3_f32, color),
                StrokeKind::Inside,
            );
            let bar = Rect::from_min_max(
                egui::pos2(outline.left() + 1.5, outline.top() + 1.5),
                egui::pos2(outline.left() + 5.0, outline.bottom() - 1.5),
            );
            painter.rect_filled(bar, CornerRadius::same(1), color.gamma_multiply(0.85));
        },
        ToolbarIcon::Menu => {
            for dy in [-4.5_f32, 0.0, 4.5] {
                painter.circle_filled(center + Vec2::new(0.0, dy), 1.5, color);
            }
        },
    }
    if enabled {
        response.on_hover_text(hint)
    } else {
        response
    }
}

/// Draws the top toolbar and the suggestions popup. Returns true when the
/// popup is on screen (so clicks on the page below it must be swallowed).
#[allow(clippy::too_many_arguments)]
pub fn toolbar(
    ui: &mut Ui,
    state: &mut UiState,
    sidebar_collapsed: bool,
    can_go_back: bool,
    can_go_forward: bool,
    bookmarked: bool,
    can_bookmark: bool,
    bookmarks: &Bookmarks,
    history: &History,
    search_url: &str,
    shield: &ShieldUi,
    actions: &mut Vec<UiAction>,
) -> bool {
    let frame = Frame::new()
        .fill(theme::BG_DEEP)
        .inner_margin(Margin {
            left: 12,
            right: 12,
            top: 8,
            bottom: 8,
        });
    let mut popup_open = false;

    Panel::top("dockie_toolbar")
        .exact_size(TOOLBAR_HEIGHT)
        .frame(frame)
        .show_inside(ui, |ui| {
            // Hairline divider under the toolbar.
            let bar = ui.max_rect();
            ui.painter().hline(
                bar.x_range(),
                bar.bottom() + 8.0,
                Stroke::new(1.0_f32, theme::BORDER),
            );

            ui.allocate_ui_with_layout(
                ui.available_size(),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;

                    let sidebar = toolbar_icon_button(
                        ui,
                        true,
                        false,
                        if sidebar_collapsed {
                            "Показати бічну панель"
                        } else {
                            "Згорнути бічну панель"
                        },
                        ToolbarIcon::Sidebar,
                    );
                    if sidebar.clicked() {
                        actions.push(UiAction::ToggleSidebar);
                    }

                    let back =
                        toolbar_icon_button(ui, can_go_back, false, "Назад (Alt+←)", ToolbarIcon::Back);
                    if back.clicked() {
                        actions.push(UiAction::Back);
                    }
                    let forward = toolbar_icon_button(
                        ui,
                        can_go_forward,
                        false,
                        "Вперед (Alt+→)",
                        ToolbarIcon::Forward,
                    );
                    if forward.clicked() {
                        actions.push(UiAction::Forward);
                    }
                    let reload =
                        toolbar_icon_button(ui, true, false, "Оновити (F5)", ToolbarIcon::Reload);
                    if reload.clicked() {
                        actions.push(UiAction::Reload);
                    }

                    let shield_hint = if !shield.enabled {
                        "Блокування реклами вимкнено".to_string()
                    } else if shield.blocked_page > 0 {
                        format!(
                            "Блокування реклами: {} на цій сторінці",
                            shield.blocked_page
                        )
                    } else {
                        "Блокування реклами".to_string()
                    };
                    let shield_button = toolbar_icon_button(
                        ui,
                        true,
                        state.shield_open,
                        &shield_hint,
                        ToolbarIcon::Shield,
                    );
                    if shield_button.clicked() {
                        state.shield_open = !state.shield_open;
                    }
                    if shield.blocked_page > 0 {
                        let badge_center = egui::pos2(
                            shield_button.rect.right() - 6.0,
                            shield_button.rect.top() + 7.0,
                        );
                        let badge_text = if shield.blocked_page > 99 {
                            "99+".to_string()
                        } else {
                            shield.blocked_page.to_string()
                        };
                        let galley = ui.painter().layout_no_wrap(
                            badge_text,
                            FontId::monospace(8.0),
                            theme::BG_DEEP,
                        );
                        let radius = 6.0_f32.max(galley.size().x / 2.0 + 2.0);
                        ui.painter()
                            .circle_filled(badge_center, radius, theme::ACCENT);
                        ui.painter().galley(
                            egui::pos2(
                                badge_center.x - galley.size().x / 2.0,
                                badge_center.y - galley.size().y / 2.0,
                            ),
                            galley,
                            theme::BG_DEEP,
                        );
                    }
                    let mut shield_popup_open = state.shield_open;
                    let mut shield_close_popup = false;
                    egui::Popup::from_response(&shield_button)
                        .open_bool(&mut shield_popup_open)
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .gap(6.0)
                        .width(320.0)
                        .frame(
                            Frame::new()
                                .fill(theme::SURFACE)
                                .stroke(Stroke::new(1.0_f32, theme::BORDER))
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::same(14))
                                .shadow(egui::Shadow {
                                    offset: [0, 12],
                                    blur: 32,
                                    spread: 0,
                                    color: Color32::from_black_alpha(120),
                                }),
                        )
                        .show(|ui| {
                            ui.set_width(292.0);
                            ui.spacing_mut().item_spacing.y = 8.0;
                            let site = if shield.site.is_empty() {
                                "Нова вкладка"
                            } else {
                                shield.site.as_str()
                            };
                            ui.label(RichText::new(site).size(15.0).color(theme::TEXT));
                            let mut enabled = shield.enabled;
                            if ui
                                .checkbox(
                                    &mut enabled,
                                    RichText::new("Блокувати рекламу і стеження").size(13.0),
                                )
                                .changed()
                            {
                                actions.push(UiAction::SetAdblockEnabled(enabled));
                            }
                            ui.label(
                                RichText::new(format!(
                                    "{} заблоковано стеження, рекламу та інше",
                                    shield.blocked_page
                                ))
                                .size(15.5)
                                .color(theme::TEXT),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "Правил: {} (вбудовані + filters.txt)",
                                    shield.rule_count
                                ))
                                .size(11.5)
                                .color(theme::MUTED),
                            );
                            if let Some(warning) = &shield.warning {
                                ui.label(
                                    RichText::new(warning).size(11.5).color(theme::DANGER),
                                );
                            }
                            ui.separator();
                            ui.horizontal(|ui| {
                                if ui
                                    .button(RichText::new("Відкрити filters.txt").size(12.0))
                                    .clicked()
                                {
                                    actions.push(UiAction::OpenFiltersFile);
                                    shield_close_popup = true;
                                }
                                if ui
                                    .button(RichText::new("Перевантажити фільтри").size(12.0))
                                    .clicked()
                                {
                                    actions.push(UiAction::ReloadFilters);
                                    shield_close_popup = true;
                                }
                            });
                        });
                    if shield_close_popup {
                        shield_popup_open = false;
                    }
                    state.shield_open = shield_popup_open;

                    let terminal_width = 32.0;
                    let star_width = 32.0;
                    let menu_width = 32.0;
                    let edit_width = (ui.available_width()
                        - star_width
                        - terminal_width
                        - menu_width
                        - 16.0)
                        .max(80.0);
                    let address_id = Id::new(ADDRESS_ID);
                    let address_focused =
                        state.focus_address || ui.memory(|memory| memory.has_focus(address_id));
                    // Soft fill with a quiet hairline when idle; only a gentle
                    // accent appears while the address bar is focused.
                    let address_frame = Frame::new()
                        .fill(theme::SURFACE)
                        .corner_radius(CornerRadius::same(10))
                        .stroke(if address_focused {
                            Stroke::new(1.0_f32, theme::ACCENT.gamma_multiply(0.6))
                        } else {
                            Stroke::new(1.0_f32, theme::BORDER.gamma_multiply(0.55))
                        });
                    let shown = address_frame.show(ui, |ui| {
                        ui.add(
                            TextEdit::singleline(&mut state.address_text)
                                .id(address_id)
                                .hint_text("Пошук або адреса")
                                .desired_width(edit_width)
                                .font(FontId::proportional(14.5))
                                .text_color(theme::TEXT)
                                .frame(Frame::NONE)
                                .margin(Margin::symmetric(14, 8)),
                        )
                    });
                    let response = shown.inner;
                    let address_rect = shown.response.rect;

                    if state.focus_address {
                        state.focus_address = false;
                        response.request_focus();
                    }
                    if response.gained_focus() {
                        // Clicking the address bar leaves the command palette.
                        state.palette.open = false;
                        state.palette.error = None;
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

                    let star = toolbar_icon_button(
                        ui,
                        can_bookmark,
                        bookmarked,
                        if bookmarked {
                            "Прибрати образ (Ctrl+D)"
                        } else {
                            "Зберегти образ (Ctrl+D)"
                        },
                        ToolbarIcon::Star(bookmarked),
                    );
                    if star.clicked() {
                        actions.push(UiAction::ToggleBookmark);
                    }

                    let terminal = toolbar_icon_button(
                        ui,
                        true,
                        state.palette.open,
                        "Командний рядок (Ctrl+K)",
                        ToolbarIcon::Terminal,
                    );
                    if terminal.clicked() {
                        actions.push(if state.palette.open {
                            UiAction::ClosePalette
                        } else {
                            UiAction::OpenPalette
                        });
                    }

                    // Browser menu (⋮): new tab, history, settings, local data.
                    let menu = toolbar_icon_button(ui, true, false, "Меню браузера", ToolbarIcon::Menu);
                    egui::Popup::menu(&menu).show(|ui| {
                        ui.set_min_width(224.0);
                        if ui
                            .add(Button::new("Нова вкладка").shortcut_text("Ctrl+T"))
                            .clicked()
                        {
                            actions.push(UiAction::NewTab);
                            ui.close();
                        }
                        if ui
                            .add(Button::new("Історія").shortcut_text("Ctrl+H"))
                            .clicked()
                        {
                            actions.push(UiAction::OpenInternal(pages::InternalPage::History));
                            ui.close();
                        }
                        if ui
                            .add(Button::new("Налаштування").shortcut_text("Ctrl+,"))
                            .clicked()
                        {
                            actions.push(UiAction::OpenInternal(pages::InternalPage::Settings));
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Відкрити теку даних").clicked() {
                            actions.push(UiAction::OpenDataDir);
                            ui.close();
                        }
                    });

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
                            let url = chosen.unwrap_or_else(|| {
                                address_input::resolve(&state.address_text, search_url)
                            });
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
                        let width = address_rect.width().max(380.0);
                        let mut clicked: Option<String> = None;
                        Area::new(Id::new("dockie_suggestions"))
                            .order(Order::Foreground)
                            .fixed_pos(egui::pos2(
                                address_rect.left(),
                                address_rect.bottom() + 5.0,
                            ))
                            .constrain(true)
                            .show(ui.ctx(), |ui| {
                                let popup_frame = Frame::new()
                                    .fill(theme::SURFACE)
                                    .stroke(Stroke::new(1.0_f32, theme::BORDER))
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(Margin::same(8))
                                    .shadow(egui::Shadow {
                                        offset: [0, 8],
                                        blur: 24,
                                        spread: 0,
                                        color: Color32::from_black_alpha(120),
                                    });
                                popup_frame.show(ui, |ui| {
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
                                        let mut job = LayoutJob::default();
                                        if suggestion.bookmarked {
                                            job.append(
                                                "• ",
                                                0.0,
                                                TextFormat {
                                                    font_id: FontId::proportional(13.0),
                                                    color: theme::ACCENT,
                                                    ..Default::default()
                                                },
                                            );
                                        }
                                        job.append(
                                            &truncate_with_ellipsis(title, 46),
                                            0.0,
                                            TextFormat {
                                                font_id: FontId::proportional(14.0),
                                                color: theme::TEXT,
                                                ..Default::default()
                                            },
                                        );
                                        job.append(
                                            "   ",
                                            0.0,
                                            TextFormat::default(),
                                        );
                                        job.append(
                                            &truncate_with_ellipsis(&suggestion.url, 56),
                                            0.0,
                                            TextFormat {
                                                font_id: FontId::proportional(12.5),
                                                color: theme::MUTED,
                                                ..Default::default()
                                            },
                                        );
                                        let row = ui.selectable_label(selected, job);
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
