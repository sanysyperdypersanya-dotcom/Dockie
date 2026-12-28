//! Internal local pages drawn by egui in the page area: History
//! (`dockie://history`) and Settings (`dockie://settings`). They are native
//! browser pages (no WebView) and read/write the local text history and prefs.

use egui::{
    Align, Button, CornerRadius, FontId, Frame, Id, Key, Layout, Margin, RichText, ScrollArea,
    Sense, Stroke, TextEdit, Ui, Vec2,
};
use dockie::datetime;
use dockie::history::{History, HistoryEntry};
use dockie::prefs::{self, Prefs};

use super::{theme, ShieldUi, UiAction};

pub const HISTORY_URL: &str = "dockie://history";
pub const SETTINGS_URL: &str = "dockie://settings";

const ROW_HEIGHT: f32 = 46.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InternalPage {
    History,
    Settings,
}

impl InternalPage {
    pub fn url(self) -> &'static str {
        match self {
            InternalPage::History => HISTORY_URL,
            InternalPage::Settings => SETTINGS_URL,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            InternalPage::History => "Історія",
            InternalPage::Settings => "Налаштування",
        }
    }
}

/// Recognises the built-in `dockie://…` pages.
pub fn internal_page(url: &str) -> Option<InternalPage> {
    match url {
        HISTORY_URL => Some(InternalPage::History),
        SETTINGS_URL => Some(InternalPage::Settings),
        _ => None,
    }
}

/// Mutable state of the internal pages (search query, settings draft).
#[derive(Clone, Debug)]
pub struct PagesState {
    pub history_search: String,
    /// Draft of the custom search template shown in Settings.
    pub settings_template: String,
    pub settings_error: Option<String>,
    pub confirm_clear_history: bool,
}

impl PagesState {
    pub fn new(prefs: &Prefs) -> Self {
        Self {
            history_search: String::new(),
            settings_template: prefs.search_url.clone(),
            settings_error: None,
            confirm_clear_history: false,
        }
    }

    /// Called when the search engine changes: keep the draft in sync.
    pub fn sync_search(&mut self, search_url: &str) {
        self.settings_template = search_url.to_string();
        self.settings_error = None;
    }

    /// Discards drafts/confirmations (reload or restart of an internal tab).
    pub fn reset_view(&mut self, prefs: &Prefs) {
        self.history_search.clear();
        self.confirm_clear_history = false;
        self.sync_search(&prefs.search_url);
    }
}

/// One row of the virtualised history list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HistoryRow {
    Header(String),
    /// Index into `History::entries()`.
    Entry(usize),
}

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

/// Builds the visible history rows: newest first, filtered by `query` (title or
/// URL, case-insensitive) and grouped under local day headers.
pub fn history_rows(entries: &[HistoryEntry], query: &str, now: u64) -> Vec<HistoryRow> {
    let needle = query.trim().to_lowercase();
    let (today_y, today_m, today_d, _, _) = datetime::local_parts(now);
    let (yesterday_y, yesterday_m, yesterday_d, _, _) =
        datetime::local_parts(now.saturating_sub(86_400));
    let today = (today_y, today_m, today_d);
    let yesterday = (yesterday_y, yesterday_m, yesterday_d);
    let mut rows = Vec::new();
    let mut last_day: Option<(i32, u32, u32)> = None;
    for (index, entry) in entries.iter().enumerate().rev() {
        if !needle.is_empty()
            && !entry.title.to_lowercase().contains(&needle)
            && !entry.url.to_lowercase().contains(&needle)
        {
            continue;
        }
        let (year, month, day, _, _) = datetime::local_parts(entry.visited_at);
        let date = (year, month, day);
        if last_day != Some(date) {
            let label = if date == today {
                "Сьогодні".to_string()
            } else if date == yesterday {
                "Вчора".to_string()
            } else {
                datetime::date_label_uk(year, month, day)
            };
            rows.push(HistoryRow::Header(label));
            last_day = Some(date);
        }
        rows.push(HistoryRow::Entry(index));
    }
    rows
}

/// A centered content column (max ~760 px) with the full page height.
fn centered_column(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let full = ui.available_rect_before_wrap();
    let width = 760.0_f32.min((full.width() - 48.0).max(240.0));
    let left = full.left() + ((full.width() - width) / 2.0).max(24.0);
    let column = egui::Rect::from_min_size(
        egui::pos2(left, full.top()),
        Vec2::new(width, full.height().max(1.0)),
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(column), |ui| {
        add(ui);
    });
}

fn counts_label(count: usize) -> String {
    let last_two = count % 100;
    let last = count % 10;
    let word = if last == 1 && last_two != 11 {
        "запис"
    } else if (2..=4).contains(&last) && !(12..=14).contains(&last_two) {
        "записи"
    } else {
        "записів"
    };
    format!("{count} {word}")
}

fn secondary_button(ui: &mut Ui, label: &str, enabled: bool) -> egui::Response {
    let button = Button::new(RichText::new(label).size(12.5).color(if enabled {
        theme::SECONDARY
    } else {
        theme::MUTED
    }))
    .fill(theme::SURFACE)
    .stroke(Stroke::new(1.0_f32, theme::BORDER));
    ui.add_enabled(enabled, button)
}

fn danger_button(ui: &mut Ui, label: &str, enabled: bool) -> egui::Response {
    let button = Button::new(RichText::new(label).size(12.5).color(theme::DANGER))
        .fill(theme::SURFACE)
        .stroke(Stroke::new(1.0_f32, theme::BORDER));
    ui.add_enabled(enabled, button)
}

fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(theme::SURFACE)
        .stroke(Stroke::new(1.0_f32, theme::BORDER))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(18))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 8.0;
            add(ui);
        });
}

fn card_title(ui: &mut Ui, title: &str) {
    ui.label(RichText::new(title).size(14.0).color(theme::TEXT));
}

fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(12.0).color(theme::MUTED));
}

/// Inline "are you sure?" row shared by the history page and settings.
fn clear_history_confirm(ui: &mut Ui, state: &mut PagesState, actions: &mut Vec<UiAction>) {
    if !state.confirm_clear_history {
        return;
    }
    Frame::new()
        .fill(theme::BG)
        .stroke(Stroke::new(1.0_f32, theme::BORDER))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Очистити всю історію? Це видалить усі записи з history.txt.")
                        .size(12.5)
                        .color(theme::SECONDARY),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if danger_button(ui, "Очистити", true).clicked() {
                        state.confirm_clear_history = false;
                        actions.push(UiAction::ClearHistory);
                    }
                    if secondary_button(ui, "Скасувати", true).clicked() {
                        state.confirm_clear_history = false;
                    }
                });
            });
        });
    ui.add_space(6.0);
}

fn draw_history_header(ui: &mut Ui, label: &str) {
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), ROW_HEIGHT),
        Sense::hover(),
    );
    ui.painter().text(
        egui::pos2(rect.left() + 2.0, rect.bottom() - 14.0),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.0),
        theme::MUTED,
    );
}

fn draw_history_entry(ui: &mut Ui, entry: &HistoryEntry, actions: &mut Vec<UiAction>) {
    let width = ui.available_width();
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, ROW_HEIGHT), Sense::click());
    let row = rect.shrink2(Vec2::new(0.0, 2.0));
    if response.hovered() {
        ui.painter()
            .rect_filled(row, CornerRadius::same(8), theme::SURFACE);
    }
    let painter = ui.painter();
    let (_, _, _, hour, minute) = datetime::local_parts(entry.visited_at);
    let time = format!("{hour:02}:{minute:02}");
    let time_galley =
        painter.layout_no_wrap(time, FontId::monospace(11.5), theme::MUTED);
    let time_x = row.right() - 12.0 - time_galley.size().x;
    painter.galley(
        egui::pos2(time_x, row.center().y - time_galley.size().y / 2.0),
        time_galley,
        theme::MUTED,
    );

    let text_left = row.left() + 12.0;
    let text_right = (time_x - 14.0).max(text_left + 40.0);
    let title = if entry.title.trim().is_empty() {
        entry.url.as_str()
    } else {
        entry.title.as_str()
    };
    let title_galley = painter.layout_no_wrap(
        super::truncate_with_ellipsis(title, 90),
        FontId::proportional(13.5),
        if response.hovered() {
            theme::TEXT
        } else {
            theme::TEXT
        },
    );
    let title_clip = egui::Rect::from_min_max(
        egui::pos2(text_left, row.top() + 4.0),
        egui::pos2(text_right, row.center().y + 1.0),
    );
    painter.with_clip_rect(title_clip).galley(
        egui::pos2(text_left, row.center().y - 17.0),
        title_galley,
        theme::TEXT,
    );

    let url_galley = painter.layout_no_wrap(
        super::truncate_with_ellipsis(&entry.url, 110),
        FontId::monospace(11.0),
        theme::MUTED,
    );
    let url_clip = egui::Rect::from_min_max(
        egui::pos2(text_left, row.center().y + 1.0),
        egui::pos2(text_right, row.bottom() - 2.0),
    );
    painter.with_clip_rect(url_clip).galley(
        egui::pos2(text_left, row.center().y - 1.0),
        url_galley,
        theme::MUTED,
    );

    let response = response.on_hover_text(format!("{}\n{}", title, entry.url));
    if response.clicked() {
        actions.push(UiAction::Navigate(entry.url.clone()));
    }
}

/// Draws the History page inside the central panel area.
pub fn show_history(
    ui: &mut Ui,
    history: &History,
    save_history: bool,
    state: &mut PagesState,
    actions: &mut Vec<UiAction>,
) {
    centered_column(ui, |ui| {
        ui.add_space(28.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Історія").size(22.0).color(theme::TEXT));
            ui.add_space(8.0);
            ui.label(
                RichText::new(counts_label(history.len()))
                    .font(FontId::monospace(12.0))
                    .color(theme::MUTED),
            );
        });
        ui.add_space(12.0);

        ui.horizontal(|ui| {
            let buttons_width = 310.0;
            let search_width = (ui.available_width() - buttons_width).max(160.0);
            ui.add(
                TextEdit::singleline(&mut state.history_search)
                    .id(Id::new("dockie_history_search"))
                    .hint_text("Пошук в історії")
                    .desired_width(search_width)
                    .font(FontId::proportional(13.5))
                    .text_color(theme::TEXT)
                    .margin(Margin::symmetric(10, 7)),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if danger_button(ui, "Очистити історію", !history.is_empty()).clicked() {
                    state.confirm_clear_history = true;
                }
                if secondary_button(ui, "Відкрити history.txt", true).clicked() {
                    actions.push(UiAction::OpenHistoryFile);
                }
            });
        });
        ui.add_space(6.0);
        clear_history_confirm(ui, state, actions);
        if !save_history {
            ui.label(
                RichText::new("Збереження історії вимкнено в налаштуваннях.")
                    .size(12.0)
                    .color(theme::AMBER),
            );
            ui.add_space(4.0);
        }

        let divider = ui.available_rect_before_wrap();
        ui.painter().hline(
            divider.x_range(),
            divider.top(),
            Stroke::new(1.0_f32, theme::BORDER),
        );
        ui.add_space(4.0);

        let rows = history_rows(history.entries(), &state.history_search, now_unix());
        if rows.is_empty() {
            ui.add_space(28.0);
            let (message, detail) = if history.is_empty() {
                (
                    "Історія порожня",
                    "Сторінки, які ви відкриваєте, з’являться тут і в локальному файлі history.txt.",
                )
            } else {
                (
                    "Нічого не знайдено",
                    "Спробуйте інший запит або очистіть пошук.",
                )
            };
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(message).size(15.0).color(theme::SECONDARY));
                ui.add_space(4.0);
                ui.label(RichText::new(detail).size(12.5).color(theme::MUTED));
            });
            return;
        }

        ScrollArea::vertical()
            .id_salt("dockie_history_scroll")
            .auto_shrink([false, false])
            .show_rows(ui, ROW_HEIGHT, rows.len(), |ui, range| {
                for row in &rows[range] {
                    match row {
                        HistoryRow::Header(label) => draw_history_header(ui, label),
                        HistoryRow::Entry(index) => {
                            if let Some(entry) = history.entries().get(*index) {
                                draw_history_entry(ui, entry, actions);
                            }
                        },
                    }
                }
            });
    });
}

/// Draws the Settings page inside the central panel area.
pub fn show_settings(
    ui: &mut Ui,
    prefs: &Prefs,
    data_dir: &str,
    history_count: usize,
    shield: &ShieldUi,
    state: &mut PagesState,
    actions: &mut Vec<UiAction>,
) {
    centered_column(ui, |ui| {
        ScrollArea::vertical()
            .id_salt("dockie_settings_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(28.0);
                ui.label(RichText::new("Налаштування").size(22.0).color(theme::TEXT));
                ui.add_space(14.0);

                // --- Search engine ---
                card(ui, |ui| {
                    card_title(ui, "Пошук");
                    hint(
                        ui,
                        "Пошукова система для адресного рядка, палітри команд і стартової сторінки.",
                    );
                    ui.add_space(2.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        for (name, template) in prefs::SEARCH_PRESETS {
                            let selected = prefs.search_url == *template;
                            if ui
                                .selectable_label(
                                    selected,
                                    RichText::new(*name).size(12.5).color(if selected {
                                        theme::TEXT
                                    } else {
                                        theme::SECONDARY
                                    }),
                                )
                                .clicked()
                                && !selected
                            {
                                state.settings_error = None;
                                actions.push(UiAction::SetSearchUrl((*template).to_string()));
                            }
                        }
                    });
                    ui.add_space(6.0);
                    hint(ui, "Власний шаблон (місце для запиту — {query}):");
                    ui.horizontal(|ui| {
                        let field_width = (ui.available_width() - 108.0).max(140.0);
                        let field = ui.add(
                            TextEdit::singleline(&mut state.settings_template)
                                .id(Id::new("dockie_settings_search_template"))
                                .desired_width(field_width)
                                .font(FontId::monospace(12.5))
                                .text_color(theme::TEXT)
                                .margin(Margin::symmetric(9, 6)),
                        );
                        if field.changed() {
                            state.settings_error = None;
                        }
                        let save = ui.add_enabled(
                            state.settings_template.trim() != prefs.search_url || state.settings_error.is_some(),
                            Button::new(RichText::new("Зберегти").size(12.5)),
                        );
                        let submit = save.clicked()
                            || (field.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
                        if submit {
                            match prefs::normalize_search_template(&state.settings_template) {
                                Some(template) => {
                                    state.settings_error = None;
                                    state.settings_template = template.clone();
                                    actions.push(UiAction::SetSearchUrl(template));
                                },
                                None => {
                                    state.settings_error = Some(
                                        "Шаблон має починатися з http:// або https:// і містити {query}."
                                            .to_string(),
                                    );
                                },
                            }
                        }
                    });
                    if let Some(error) = &state.settings_error {
                        ui.label(RichText::new(error).size(12.0).color(theme::DANGER));
                    }
                });

                // --- Startup ---
                card(ui, |ui| {
                    card_title(ui, "Запуск");
                    let mut restore = prefs.restore_session;
                    if ui
                        .radio_value(
                            &mut restore,
                            true,
                            RichText::new("Відновлювати попередню сесію").size(13.5),
                        )
                        .changed()
                    {
                        actions.push(UiAction::SetRestoreSession(restore));
                    }
                    if ui
                        .radio_value(
                            &mut restore,
                            false,
                            RichText::new("Відкривати стартову сторінку").size(13.5),
                        )
                        .changed()
                    {
                        actions.push(UiAction::SetRestoreSession(restore));
                    }
                    hint(
                        ui,
                        "Відновлення повертає вкладки, папки Ship і призупинені вкладки з session.json.",
                    );
                });

                // --- History ---
                card(ui, |ui| {
                    card_title(ui, "Історія");
                    let mut save = prefs.save_history;
                    if ui
                        .checkbox(
                            &mut save,
                            RichText::new("Зберігати історію відвідувань").size(13.5),
                        )
                        .changed()
                    {
                        actions.push(UiAction::SetSaveHistory(save));
                    }
                    hint(
                        ui,
                        &format!(
                            "Локальний текстовий файл history.txt · {}.",
                            counts_label(history_count)
                        ),
                    );
                    ui.horizontal(|ui| {
                        if secondary_button(ui, "Відкрити history.txt", true).clicked() {
                            actions.push(UiAction::OpenHistoryFile);
                        }
                        if danger_button(ui, "Очистити історію", true).clicked() {
                            state.confirm_clear_history = true;
                        }
                    });
                    clear_history_confirm(ui, state, actions);
                });

                // --- Ad blocking ---
                card(ui, |ui| {
                    card_title(ui, "Блокування реклами");
                    let mut adblock = prefs.adblock_enabled;
                    if ui
                        .checkbox(
                            &mut adblock,
                            RichText::new("Блокувати рекламу і стеження").size(13.5),
                        )
                        .changed()
                    {
                        actions.push(UiAction::SetAdblockEnabled(adblock));
                    }
                    hint(
                        ui,
                        &format!(
                            "Заблоковано за сесію: {}. Правил: {} (вбудовані + filters.txt).",
                            shield.blocked_total, shield.rule_count
                        ),
                    );
                    if let Some(warning) = &shield.warning {
                        ui.label(RichText::new(warning).size(11.5).color(theme::DANGER));
                    }
                    ui.horizontal(|ui| {
                        if secondary_button(ui, "Відкрити filters.txt", true).clicked() {
                            actions.push(UiAction::OpenFiltersFile);
                        }
                        if secondary_button(ui, "Перевантажити фільтри", true).clicked() {
                            actions.push(UiAction::ReloadFilters);
                        }
                    });
                });

                // --- Performance ---
                card(ui, |ui| {
                    card_title(ui, "Продуктивність");
                    let mut single_process = !prefs.multiprocess;
                    if ui
                        .checkbox(
                            &mut single_process,
                            RichText::new("Один процес замість кількох (менше пам’яті)").size(13.5),
                        )
                        .changed()
                    {
                        actions.push(UiAction::SetMultiprocess(!single_process));
                    }
                    hint(ui, "Набуде чинності після перезапуску Dockie.");
                });

                // --- Local data ---
                card(ui, |ui| {
                    card_title(ui, "Дані");
                    hint(ui, "Усе зберігається лише локально: без акаунтів, синхронізації та телеметрії.");
                    ui.label(
                        RichText::new(data_dir)
                            .font(FontId::monospace(12.0))
                            .color(theme::SECONDARY),
                    );
                    if secondary_button(ui, "Відкрити теку даних", true).clicked() {
                        actions.push(UiAction::OpenDataDir);
                    }
                });

                ui.add_space(20.0);
            });
    });
}

/// Frozen screen for a paused internal page.
pub fn show_paused(ui: &mut Ui, tab_id: u64, title: &str, actions: &mut Vec<UiAction>) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.35).max(48.0));
        ui.label(RichText::new("Вкладку призупинено").size(18.0).color(theme::TEXT));
        ui.add_space(6.0);
        ui.label(
            RichText::new(format!(
                "«{title}» не отримує ввід і не оновлюється, поки стоїть на паузі."
            ))
            .size(12.5)
            .color(theme::MUTED),
        );
        ui.add_space(14.0);
        if ui.button(RichText::new("Продовжити").size(13.0)).clicked() {
            actions.push(UiAction::ResumeTab(tab_id));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use dockie::history::History;

    fn sample_history(times: &[u64]) -> History {
        let mut history = History::default();
        for (i, &time) in times.iter().enumerate() {
            history.record(&format!("https://site{i}.example/"), &format!("Title {i}"), time);
        }
        history
    }

    #[test]
    fn rows_are_newest_first_grouped_by_local_day() {
        let now: u64 = 1_798_464_340;
        // Two visits today (one hour apart), one yesterday, one ten days ago.
        let today_early = now.saturating_sub(3_600);
        let yesterday = now.saturating_sub(86_400);
        let old = now.saturating_sub(86_400 * 10);
        let history = sample_history(&[old, yesterday, today_early, now]);
        let rows = history_rows(history.entries(), "", now);

        let headers: Vec<&str> = rows
            .iter()
            .filter_map(|row| match row {
                HistoryRow::Header(label) => Some(label.as_str()),
                HistoryRow::Entry(_) => None,
            })
            .collect();
        assert_eq!(headers.len(), 3);
        assert_eq!(headers[0], "Сьогодні");
        assert_eq!(headers[1], "Вчора");
        let (old_year, old_month, old_day, _, _) = datetime::local_parts(old);
        assert_eq!(headers[2], datetime::date_label_uk(old_year, old_month, old_day));

        // Entries: newest first.
        let entries: Vec<usize> = rows
            .iter()
            .filter_map(|row| match row {
                HistoryRow::Entry(index) => Some(*index),
                HistoryRow::Header(_) => None,
            })
            .collect();
        assert_eq!(entries, vec![3, 2, 1, 0]);
        // The two most recent entries share one "Сьогодні" header.
        assert_eq!(
            rows.iter()
                .filter(|row| matches!(row, HistoryRow::Header(label) if label == "Сьогодні"))
                .count(),
            1
        );
    }

    #[test]
    fn rows_filter_by_title_or_url_case_insensitively() {
        let now: u64 = 1_798_464_340;
        let mut history = History::default();
        history.record("https://rust-lang.org/", "Rust Language", now);
        history.record("https://example.test/", "Example Domain", now - 10);
        history.record("https://docs.rs/serde", "Serde docs", now - 20);

        let by_title = history_rows(history.entries(), "rust", now);
        let indices: Vec<usize> = by_title
            .iter()
            .filter_map(|row| match row {
                HistoryRow::Entry(index) => Some(*index),
                HistoryRow::Header(_) => None,
            })
            .collect();
        assert_eq!(indices, vec![0]);

        let by_url = history_rows(history.entries(), "DOCS.RS", now);
        let indices: Vec<usize> = by_url
            .iter()
            .filter_map(|row| match row {
                HistoryRow::Entry(index) => Some(*index),
                HistoryRow::Header(_) => None,
            })
            .collect();
        assert_eq!(indices, vec![2]);

        let none = history_rows(history.entries(), "no-such-thing", now);
        assert!(none.is_empty());
        // Empty query shows everything.
        let all = history_rows(history.entries(), "   ", now);
        assert_eq!(
            all.iter().filter(|row| matches!(row, HistoryRow::Entry(_))).count(),
            3
        );
    }

    #[test]
    fn internal_page_urls_are_recognised() {
        assert_eq!(internal_page("dockie://history"), Some(InternalPage::History));
        assert_eq!(internal_page("dockie://settings"), Some(InternalPage::Settings));
        assert_eq!(internal_page("https://history"), None);
        assert_eq!(InternalPage::History.url(), "dockie://history");
        assert_eq!(InternalPage::Settings.title(), "Налаштування");
    }

    #[test]
    fn counts_label_uses_ukrainian_plurals() {
        assert_eq!(counts_label(1), "1 запис");
        assert_eq!(counts_label(2), "2 записи");
        assert_eq!(counts_label(5), "5 записів");
        assert_eq!(counts_label(11), "11 записів");
        assert_eq!(counts_label(21), "21 запис");
        assert_eq!(counts_label(22), "22 записи");
    }
}
