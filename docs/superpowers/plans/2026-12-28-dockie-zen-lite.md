# Dockie Zen-lite Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [x]`) syntax for tracking.

**Goal:** Додати Dockie стриманий Zen-подібний UX/UI (згортання панелі Ship, меню ⋮, внутрішні сторінки Історії й Налаштувань), локальний текстовий `history.txt` і нові вбудовані команди, не перевантажуючи інтерфейс.

**Architecture:** Чиста логіка (дати, текстова історія, prefs, команди) — у бібліотеці `dockie` з тестами. Внутрішні сторінки `dockie://history`/`dockie://settings` малюються egui у зоні сторінки без `WebView`; звичайні сторінки й далі йдуть через Servo. Стартова сторінка лишається локальним `data:` URL і отримує шаблон пошуку через JS.

**Tech Stack:** Rust 2024, Servo 0.9, egui 0.34.3, serde/serde_json; без нових залежностей.

**Spec:** `docs/superpowers/specs/2026-12-28-dockie-zen-lite-design.md`

## Global Constraints
- Усі нові написи українською; кольори лише з `ui::theme` (`BG`, `BG_DEEP`, `SURFACE`, `SURFACE_HI`, `BORDER`, `BORDER_STRONG`, `TEXT`, `SECONDARY`, `MUTED`, `ACCENT`, `DANGER`).
- Без нових крейтів у `Cargo.toml`; уся логіка локальна, жодних фонових мережевих запитів.
- `history.json` лишається лише для одноразової міграції; новий файл — `history.txt` (UTF-8).
- Внутрішні сторінки не додаються в історію/закладки; пауза й сесія працюють як для звичайних вкладок.
- Тести: `cargo test --release --lib` і `cargo test --release --bin dockie`; збірка `cargo build --release` без попереджень.

## Review Focus
- Пошкоджений/частково записаний `history.txt` або назва з табуляцією/переносом не має ламати завантаження чи дублювати записи.
- Внутрішня вкладка після кліку по історії/введення адреси має стати звичайною сторінкою Servo без втрати вкладки й без падіння.
- Зміна пошукової системи має одразу впливати на адресний рядок, палітру та пошук зі стартової сторінки, а невалідний шаблон — не зберігатися.
- Активна внутрішня вкладка не повинна відправляти клавіші/кліки у прихований `WebView` і не має показувати чужу сторінку з framebuffer.
- Пауза внутрішньої вкладки/відновлення сесії з `dockie://…` не має губити вкладку чи показувати порожнечу.

---

### Task 1: `datetime` — дати/час без нових залежностей

**Files:** Create `src/datetime.rs`; Modify `src/lib.rs`.

**Interfaces (Produces):**
- `pub fn civil_from_unix(secs: u64) -> (i32, u32, u32, u32, u32, u32)`
- `pub fn unix_from_civil(year: i32, month: u32, day: u32, hour: u32, minute: u32, second: u32) -> Option<u64>`
- `pub fn format_iso_utc(secs: u64) -> String` (`YYYY-MM-DDTHH:MM:SSZ`)
- `pub fn parse_iso_utc(text: &str) -> Option<u64>`
- `pub fn local_parts(secs: u64) -> (i32, u32, u32, u32, u32)` (рік, місяць, день, година, хвилина; Windows FFI `SystemTimeToTzSpecificLocalTime(NULL, …)`, інакше UTC)
- `pub fn month_name_uk(month: u32) -> &'static str` (січня…грудня)
- `pub fn date_label_uk(year: i32, month: u32, day: u32) -> String` (`28 грудня 2026`)

- [x] Тести: epoch `0` → `1970-01-01T00:00:00Z`; `1_700_000_000` → `2023-11-14T22:13:20Z`; `951_782_400` → `2000-02-29T00:00:00Z`; roundtrip `unix_from_civil(civil_from_unix(x)) == Some(x)`; `parse_iso_utc` відхиляє сміття/неіснуючі дати; `local_parts` повертає місяць 1..=12 і дату в межах ±1 дня від UTC; `date_label_uk(2026,12,28) == "28 грудня 2026"`.
- [x] Реалізувати (алгоритм Howard Hinnant для civil↔days; парсер ISO суворо 20 символів з `Z`).
- [x] `cargo test --release --lib datetime`, коміт.

### Task 2: `history.txt` і міграція з `history.json`

**Files:** Modify `src/history.rs`.

**Interfaces (Produces):**
- `pub const HISTORY_FILE: &str = "history.txt";`
- `History::load_from(path: &Path) -> Self` — читає текст; якщо файлу немає, а поруч `history.json` існує — парсить JSON, зберігає `history.txt` (міграція), повертає записи.
- `History::save_to(path: &Path) -> io::Result<()>` — атомарний текстовий запис (`crate::write_text_atomic` або `write_json_atomic`-подібний хелпер у `lib.rs`).
- `pub fn format_text(&self) -> String`: два рядки-коментарі `# Dockie history …` / `# час (UTC, ISO 8601) <TAB> назва <TAB> URL`, далі рядки `format_iso_utc(visited_at)\tescape(title)\tescape(url)`; escape: `\`→`\\`, TAB→`\t`, LF→`\n`, CR→`\r`.
- `pub fn parse_text(text: &str) -> Vec<HistoryEntry>` — ігнорує порожні/`#`-рядки й биті рядки, unescape, обрізає до `MAX_ENTRIES` (лишає новіші).

- [x] Оновити наявні тести на `history.txt`; додати: roundtrip з назвою, що містить табуляцію/перенос/бекслеш; биті рядки пропускаються; міграція з `history.json` створює `history.txt`; `record`/`update_title`/ліміт без змін.
- [x] `cargo test --release --lib history`, коміт.

### Task 3: prefs, команди, `dockie://` в адресному рядку

**Files:** Modify `src/prefs.rs`, `src/command.rs`, `src/address_input.rs`.

**Interfaces (Produces):**
- `Prefs`: додати `pub restore_session: bool` (true), `pub save_history: bool` (true), `pub sidebar_collapsed: bool` (false); `#[serde(default)]` лишає старі `prefs.json` сумісними.
- `pub const SEARCH_PRESETS: &[(&str, &str)]` — DuckDuckGo (`https://duckduckgo.com/?q={query}`), Google (`https://www.google.com/search?q={query}`), Bing (`https://www.bing.com/search?q={query}`), Brave (`https://search.brave.com/search?q={query}`), Startpage (`https://www.startpage.com/sp/search?query={query}`).
- `pub fn normalize_search_template(input: &str) -> Option<String>` — trim; `http://`/`https://`; містить `{query}`.
- `Command`: додати `History`, `Settings`, `Pause`, `Resume`; `parse`: `history|hist`, `settings|prefs`, `pause|stop`, `resume|unpause`; `USAGE` + тексти помилок оновлені.
- `address_input::resolve`: `dockie://` повертається як є (не стає пошуковим запитом).

- [x] Тести prefs (нові поля, старі файли, пресети валідні, `normalize_search_template` відхиляє порожнє/без `{query}`/не http(s)); команди (парсинг нових, usage містить усі 9, помилка згадує нові); resolve для `dockie://history` і `dockie://settings`.
- [x] Реалізувати; `cargo test --release --lib prefs command address_input`, коміт.

### Task 4: стартова сторінка — пошук через шаблон із налаштувань

**Files:** Modify `src/start_page.rs`.

**Interfaces (Produces):**
- `start_url(bookmarks: &[Bookmark], status: &StartStatus, data_dir: &str, search_url: &str) -> String`.
- У HTML: `<form class="search" id="c-search" action="#" method="get">` + `<script>` з обробником `submit`: `preventDefault()`, бере `input[name=q]`, `location.href = String(window.__dockieSearchTemplate || "<default>").replace("{query}", encodeURIComponent(q))`; перед скриптом `window.__dockieSearchTemplate = <js-string>`. JS-рядок: JSON-encoding з екрануванням `<` як `\u003c`.
- Прибрати жорстко закодований `https://duckduckgo.com/` з форми (лишити в fallback скрипта).

- [x] Оновити тести `start_url` (4 аргументи); перевірити наявність `id="c-search"`, шаблону пошуку в HTML, відсутність жорсткого DuckDuckGo у формі, екранування `</script>`; наявні тести images/counters лишаються.
- [x] `cargo test --release --bin dockie start_page`, коміт.

### Task 5: внутрішні сторінки (`ui/pages.rs`)

**Files:** Create `src/ui/pages.rs`; Modify `src/ui/mod.rs` (модуль, `UiAction`, тулбар), `src/ui/palette.rs`, `src/ui/dock.rs`.

**Interfaces (Produces):**
- `pub enum InternalPage { History, Settings }` з `url()` (`dockie://history`, `dockie://settings`) і `title()` (`Історія`, `Налаштування`); `pub fn internal_page(url: &str) -> Option<InternalPage>`.
- `pub struct PagesState { history_search, settings_template, settings_error, confirm_clear_history }`, `PagesState::new(&Prefs)`, `sync_search(&mut self, search_url: &str)`.
- `pub enum HistoryRow { Header(String), Entry(usize) }`; `pub fn history_rows(entries: &[HistoryEntry], query: &str, now: u64) -> Vec<HistoryRow>` (новіші вгорі; групи за локальним днем: «Сьогодні», «Вчора», `date_label_uk`; регістронезалежний пошук за назвою/URL).
- `pub fn show_history(ui, active_tab, history, save_history, state, actions)` — заголовок + кількість, поле пошуку, кнопки «Відкрити history.txt» і «Очистити історію» (з inline-підтвердженням), віртуалізований `ScrollArea::show_rows` (рядок 46 px), клік по запису → `UiAction::Navigate(url)`.
- `pub fn show_settings(ui, active_tab, prefs, data_dir, history_count, state, actions)` — картки: Пошук (пресети + шаблон + «Зберегти», помилка якщо невалідний), Запуск (2 варіанти), Історія (чекбокс, кнопки), Продуктивність (один процес, примітка про перезапуск), Дані (шлях + кнопка).
- `pub fn show_paused(ui, active_tab, title, actions)` — заморожений екран із кнопкою «Продовжити».
- Нові `UiAction`: `ToggleSidebar`, `OpenInternal(InternalPage)`, `OpenDataDir`, `SetSearchUrl(String)`, `SetRestoreSession(bool)`, `SetSaveHistory(bool)`, `SetMultiprocess(bool)`, `ClearHistory`, `OpenHistoryFile`.
- `toolbar(...)`: новий параметр `sidebar_collapsed: bool`; ліворуч кнопка-іконка бічної панелі (`ToolsbarIcon::Sidebar`), праворуч після `>_` — кнопка меню `⋮` (`Popup`/`menu_button`) з пунктами: Нова вкладка, Історія, Налаштування, Відкрити теку даних; ширина адресного рядка враховує обидві нові кнопки.
- `palette.rs`: `describe` для нових команд; `dock.rs`: хрестик вкладки малюється/клікається лише коли `is_active || response.hovered()`.

- [x] Тести `history_rows` (фільтр, порядок, «Сьогодні»/«Вчора», групування) у `#[cfg(test)]` bin; оновити `command` usage тест за потреби.
- [x] Реалізувати; `cargo check --release`, коміт.

### Task 6: інтеграція в `app.rs`

**Files:** Modify `src/app.rs`, `src/main.rs` (за потреби), `src/ui/mod.rs`.

- [x] `Running`: поле `pages: PagesState` (ініціалізація з prefs); у `redraw` деструктурувати `pages` і `data_dir`.
- [x] `redraw`: якщо активна вкладка — внутрішня: `CentralPanel` із `Frame::fill(theme::BG)` малює `show_history`/`show_settings`/`show_paused`; пропустити `PaintCallback` (не блитити framebuffer); інакше як раніше. `can_bookmark` — лише для не-внутрішніх URL. Панель Ship викликати лише коли `!prefs.sidebar_collapsed`.
- [x] `open_internal_tab_in(container: Option<u64>, page)`, `active_internal_page()`, `tab_internal_page(tab_id)`.
- [x] `navigate_active`: `dockie://history|settings` → перетворити поточну вкладку на внутрішню (прибрати webview, встановити title/url, active page state reset, sync); звичайна адреса на внутрішній вкладці → створити `WebView` для цієї вкладки й завантажити (без нової вкладки).
- [x] `page_input_blocked` += внутрішня вкладка; `record_history_for`/`TitleChanged` поважають `prefs.save_history`; шляхи історії — `history::HISTORY_FILE`.
- [x] `restore_session`: `dockie://…` → вкладка без webview; `Running::new`: `if initial_urls.is_empty() { if prefs.restore_session { restore } else { open_new_tab } }`.
- [x] `duplicate_tab` для внутрішніх; `reload_active`/`hard_reload_active` скидають стан сторінки (template з prefs, пошук/підтвердження).
- [x] `handle_shortcut`: `Ctrl+H` → `OpenInternal(History)`, `Ctrl+,` → `OpenInternal(Settings)` (physical `KeyCode::KeyH`, `KeyCode::Comma`).
- [x] `handle_action`: нові дії; `ToggleSidebar`/`Set*` зберігають `prefs.json` (`save_prefs`), `SetSearchUrl` оновлює `pages.settings_template`, `refresh_start_pages`; `ClearHistory` чистить + зберігає; `OpenHistoryFile` зберігає й відкриває файл типовою програмою (`cmd /C start "" <path>`, macOS `open`, Linux `xdg-open`); `OpenDataDir` → `open_data_dir()`.
- [x] `run_palette_command`: нові команди (History/Settings → нова внутрішня вкладка; Pause → `pause_tab` активної, Resume → `resume_tab` активної).
- [x] `refresh_start_pages`: додає `window.__dockieSearchTemplate = <js>`; `open_new_tab_in`/`fresh_start_url` передають `prefs.search_url`; `save_history`/`shutdown` пишуть `history.txt`.
- [x] `cargo check --release`, усі тести, коміт.

### Task 7: документація й перевірка

- [x] Оновити README (Zen-lite UX, Ship, згортання, меню, історія в `history.txt`, сторінки Історія/Налаштування, нові команди, нові поля prefs).
- [x] `cargo test --release --lib`, `cargo test --release --bin dockie`, `cargo build --release` — без попереджень.
- [x] Ручна перевірка в живому вікні: меню ⋮, згортання/розгортання панелі, `Ctrl+H`/`Ctrl+,`, історія (пошук, перехід, очищення, `history.txt`), налаштування (пошук, запуск, історія, multiprocess, тека), стартова з новою пошуковою системою, палітра (нові команди, run), пауза/відновлення, сесія з внутрішніми вкладками.
- [x] Оновити план/README, коміт і push, перезапустити Dockie.

## Журнал виконання (28.12.2026)

- Тести: `cargo test --release --lib` — 69/69; `cargo test --release --bin dockie` — 12/12;
  `cargo check --release` і `cargo build --release` — без попереджень.
- Рішення під час виконання:
  - `Ruling: працювати в main` — спільне робоче дерево з паралельною сесією, яка комітить у main;
    окрема гілка розірвала б історію та конфліктувала б із нею.
  - `Ruling: BOM у history.txt/history.json` — PowerShell/Notepad можуть зберегти UTF-8 з BOM;
    `strip_bom` перед парсингом, додано тест.
  - `Ruling: центрована колонка внутрішніх сторінок` — `UiBuilder::max_rect` замість `ui.horizontal`,
    бо вкладений `ScrollArea` отримував замалу висоту.
  - `Ruling: фокус egui на внутрішніх сторінках` — `enter_page_mode` не викликає `stop_text_input`
    для внутрішніх сторінок, щоб клік у поле пошуку історії не збивав фокус; `close_palette` і
    `run_palette_command` зупиняють ввід явно.
  - `Ruling: жива передача шаблону пошуку` — `refresh_start_pages` оновлює
    `window.__dockieSearchTemplate` перед перевіркою лічильників і більше не виходить достроково,
    тож «Образи» на відкритих дашбордах теж оновлюються.
- Перевірено в живому вікні (`DOCKIE_DATA_DIR=C:\Temp\opencode\dockie-zen-test`): міграція
  `history.json` → `history.txt` (3 записи), меню ⋮, «Історія» (пошук «example», перехід у цю ж вкладку
  на example.com), «Налаштування» (пресет Google, невалідний шаблон → помилка без збереження, валідний
  кастомний шаблон, згортання/розгортання панелі, вимкнення збереження історії → example.org не записано,
  очищення історії з підтвердженням, «Відкрити history.txt» → Блокнот, `multiprocess=false`,
  `restore_session=false` → після перезапуску лише стартова), палітра `pause`/`history` (легенда з 9
  команд), оверлей паузи внутрішньої вкладки, пошук зі стартової сторінки через JS-шаблон (DuckDuckGo),
  відновлення сесії з `dockie://history`, «Відкрити теку даних» з меню.
