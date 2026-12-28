# Верхня стрічка вкладок і відкладені вкладки — план реалізації

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Відкриті вкладки показувати у верхній горизонтальній стрічці як у Chrome, а контейнери Ship перетворити на полиці відкладених вкладок із перетягуванням між стрічкою та папками.

**Architecture:** `TabList` розділяє відкриті вкладки (`TabEntry`, з WebView в app) і відкладені (`StoredTab` у `Container`, без WebView). `SessionState` отримує нове поле `open` і мігрує старий формат. UI має новий верхній модуль `tab_bar.rs` над тулбаром; `dock.rs` показує папки з відкладеними вкладками; перетягування керується `DockDrag` у `UiState`.

**Tech Stack:** Rust 2024, egui 0.34, serde/serde_json; без нових залежностей.

**Spec:** `docs/superpowers/specs/2026-12-28-dockie-top-tabs-stored-tabs-design.md`

## Global Constraints

- Без нових крейтів у `Cargo.toml`.
- Українська локалізація всіх підписів; стриманий стиль Dockie з `src/ui/theme.rs`.
- Відкладені вкладки не мають WebView, не рахуються в `running`/`paused`.
- `+`/`Ctrl+T` завжди створює відкриту вкладку зверху.
- Відкладання останньої відкритої вкладки відкриває нову стартову; закриття останньої (×/Ctrl+W) як і раніше закриває застосунок.
- Не чіпати сторонній незакомічений файл `docs/superpowers/plans/2026-12-28-sidebar-containers.md`.
- Проміжні коміти робити лише на стані, де `cargo test --release --lib` і `cargo test --release --bin dockie` проходять (паралельна сесія працює в тому самому `main`).

## Review Focus

- Відкладання останньої відкритої вкладки (особливо призупиненої) не завершує застосунок: відкривається нова стартова, WebView і пауза звільняються.
- Відкладена вкладка з порожнім URL (стартова) або `dockie://…` коректно відкривається з папки й після перезапуску.
- Старий `session.json` із кількома папками (включно зі згорнутими), паузою та активним індексом відновлює всі вкладки зверху й лишає копії в папках; плаский legacy не дублює вкладки в папці.
- Перетягування зі скасуванням (`Esc`, відпускання поза ціллю, згорнутий сайдбар) не змінює ні відкриті, ні відкладені вкладки; падіння на згорнуту папку розгортає її й додає вкладку в кінець.
- Перетягування відкритої вкладки на папку/відкладеної в стрічку зберігає порядок і активну вкладку за правилами дизайну (правий сусід при відкладанні, відкрита стає активною).

---

### Task 1: Вертикальний зріз — нова модель, сесія, верхня стрічка, полиці без drag

**Files:**
- Modify: `src/tabs.rs`
- Modify: `src/session.rs`
- Modify: `src/ui/mod.rs`
- Create: `src/ui/tab_bar.rs`
- Modify: `src/ui/dock.rs`
- Modify: `src/app.rs`

**Interfaces:**
- Consumes: поточні `TabList`, `SessionState`, `UiAction`, `UiState`, `app::Running`.
- Produces (для Task 2 і подальших):
  - `pub struct StoredTab { pub id: u64, pub title: String, pub url: String }`
  - `pub struct Container { pub id: u64, pub name: String, pub collapsed: bool, pub tabs: Vec<StoredTab> }`
  - `pub struct TabEntry { pub id: u64, pub title: String, pub url: String }`
  - `TabList::{open, open_at, add_stored, store_tab, open_stored, move_stored_tab, delete_stored, stored_tab, stored_in, move_open_tab, move_container, remove_container, stored_location}` (деталі нижче).
  - `SessionState { tabs: Vec<SessionTab>, containers: Vec<SessionContainer>, open: Vec<SessionTab>, active: usize }`.
  - `UiAction` без `NewTabIn`/`MoveTab`/`MoveTabTo`; нові `OpenStored(u64, usize)` (`usize::MAX` = в кінець), `DeleteStoredTab(u64)`, `StoreTab(u64, u64, usize)`, `SaveActiveTabTo(u64)`, `MoveStoredTab(u64, u64, usize)`; `MoveOpenTab(u64, usize)` і `MoveContainer(u64, usize)` додаються в Task 2.
  - `tab_bar::show(ui, tabs, active, paused, &mut actions)` малює верхню стрічку; `app::redraw` викликає її перед `ui::toolbar`.
  - `dock::show_sidebar(ui, tabs, renaming, actions)` (колишній `tab_strip`, без drag-параметрів і `paused` у Task 1).

- [ ] **Step 1: Написати failing-тести нової моделі в `src/tabs.rs`**

Замінити старі тести контейнерних вкладок на тести нової семантики. Ключові:

```rust
#[test]
fn open_tabs_are_only_in_top_strip_and_open_creates_default_container() {
    let mut tabs = TabList::new();
    let a = tabs.open("A", "https://a/");
    let b = tabs.open("B", "https://b/");
    assert_eq!(tabs.containers().len(), 1);
    assert_eq!(tabs.containers()[0].name, "container 1");
    assert!(tabs.containers()[0].tabs.is_empty());
    assert_eq!(tabs.tabs().iter().map(|t| t.id).collect::<Vec<_>>(), vec![a, b]);
    assert_eq!(tabs.active_id(), Some(b));
}

#[test]
fn store_tab_moves_open_tab_to_container_and_updates_active() {
    let mut tabs = TabList::new();
    let a = tabs.open("A", "https://a/");
    let b = tabs.open("B", "https://b/");
    let c = tabs.open("C", "https://c/");
    let shelf = tabs.create_container("Полиця");
    assert!(tabs.store_tab(c, shelf, usize::MAX));
    assert_eq!(tabs.tabs().iter().map(|t| t.id).collect::<Vec<_>>(), vec![a, b]);
    assert_eq!(tabs.active_id(), Some(b));
    let stored = tabs.stored_tab(c).unwrap();
    assert_eq!((stored.title.as_str(), stored.url.as_str()), ("C", "https://c/"));
    assert!(!tabs.container(shelf).unwrap().collapsed);
    assert!(tabs.store_tab(b, shelf, 0));
    assert_eq!(tabs.stored_in(shelf).iter().map(|t| t.id).collect::<Vec<_>>(), vec![b, c]);
    assert!(tabs.store_tab(a, shelf, usize::MAX));
    assert_eq!(tabs.active_id(), None);
}

#[test]
fn open_stored_inserts_at_index_activates_and_keeps_id() {
    let mut tabs = TabList::new();
    let a = tabs.open("A", "https://a/");
    let b = tabs.open("B", "https://b/");
    let shelf = tabs.create_container("Полиця");
    assert!(tabs.store_tab(a, shelf, usize::MAX));
    assert_eq!(tabs.active_id(), Some(b));
    assert!(tabs.open_stored(a, 0));
    assert!(tabs.stored_tab(a).is_none());
    assert_eq!(tabs.tabs().iter().map(|t| t.id).collect::<Vec<_>>(), vec![a, b]);
    assert_eq!(tabs.active_id(), Some(a));
    assert!(tabs.open_stored(a, 0));
    assert_eq!(tabs.tabs().iter().map(|t| t.id).collect::<Vec<_>>(), vec![a, b]);
    assert_eq!(tabs.active_id(), Some(a));
}

#[test]
fn stored_tabs_reorder_move_between_containers_and_delete() {
    let mut tabs = TabList::new();
    let a = tabs.open("A", "");
    let b = tabs.open("B", "");
    let c = tabs.open("C", "");
    let one = tabs.create_container("Одна");
    let two = tabs.create_container("Друга");
    tabs.store_tab(a, one, 0);
    tabs.store_tab(b, one, 0);
    tabs.store_tab(c, two, 0);
    assert!(tabs.move_stored_tab(b, one, 1));
    assert_eq!(tabs.stored_in(one).iter().map(|t| t.id).collect::<Vec<_>>(), vec![a, b]);
    assert!(tabs.move_stored_tab(b, two, 0));
    assert_eq!(tabs.stored_in(one).iter().map(|t| t.id).collect::<Vec<_>>(), vec![a]);
    assert_eq!(tabs.stored_in(two).iter().map(|t| t.id).collect::<Vec<_>>(), vec![b, c]);
    assert!(tabs.delete_stored(b));
    assert!(tabs.stored_tab(b).is_none());
    assert!(!tabs.delete_stored(b));
}

#[test]
fn move_open_tab_reorders_without_changing_active_or_containers() {
    let mut tabs = TabList::new();
    let a = tabs.open("A", "");
    let b = tabs.open("B", "");
    let c = tabs.open("C", "");
    assert!(tabs.move_open_tab(c, 0));
    assert_eq!(tabs.tabs().iter().map(|t| t.id).collect::<Vec<_>>(), vec![c, a, b]);
    assert_eq!(tabs.active_id(), Some(c));
    assert!(!tabs.move_open_tab(999, 0));
}

#[test]
fn remove_container_deletes_only_its_stored_tabs() {
    let mut tabs = TabList::new();
    let a = tabs.open("A", "");
    let one = tabs.containers()[0].id;
    let two = tabs.create_container("Друга");
    let b = tabs.open("B", "");
    tabs.store_tab(b, two, 0);
    let removed = tabs.remove_container(two).unwrap();
    assert_eq!(removed, vec![b]);
    assert_eq!(tabs.active_id(), Some(a));
    assert!(tabs.container(two).is_none());
    assert!(tabs.remove_container(one).is_none());
}

#[test]
fn add_stored_appends_without_changing_open_tabs_or_active() {
    let mut tabs = TabList::new();
    let a = tabs.open("A", "");
    let shelf = tabs.create_container("Полиця");
    let stored = tabs.add_stored(shelf, "Saved", "https://saved/").unwrap();
    assert_eq!(tabs.stored_tab(stored).unwrap().title, "Saved");
    assert_eq!(tabs.active_id(), Some(a));
    assert_eq!(tabs.stored_location(stored), Some((shelf, 0)));
    assert!(tabs.add_stored(999, "X", "https://x/").is_none());
}
```

Решту старих тестів (`close_*`, `next/prev`, `select_shortcut`, `title/url`, `rename/toggle`, `move_container`) адаптувати до нових сигнатур: `open_in` більше немає, `move_tab`/`move_tab_to` замінено на `move_stored_tab`, `activate_id` не розгортає папки.

- [ ] **Step 2: Запустити тести й переконатися, що вони падають через відсутні API**

Run: `cargo test --release --lib`
Expected: FAIL (немає `StoredTab`, `store_tab`, `open_stored`, `stored_in`, `delete_stored` тощо).

- [ ] **Step 3: Реалізувати нову модель у `src/tabs.rs`**

Структури:

```rust
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredTab { pub id: u64, pub title: String, pub url: String }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Container { pub id: u64, pub name: String, pub collapsed: bool, pub tabs: Vec<StoredTab> }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabEntry { pub id: u64, pub title: String, pub url: String }
```

Сигнатури (реалізувати точні семантики):
- `pub fn open_at(&mut self, index: usize, title: impl Into<String>, url: impl Into<String>) -> u64` — якщо контейнерів немає, `ensure_default_container()`; вставляє відкриту вкладку на `index.min(len)` і робить активною.
- `pub fn open(&mut self, title: impl Into<String>, url: impl Into<String>) -> u64` — `open_at(usize::MAX, …)`.
- `pub fn add_stored(&mut self, container_id: u64, title: impl Into<String>, url: impl Into<String>) -> Option<u64>` — додає відкладену вкладку в кінець папки (для відновлення сесії), не змінює відкриті/активну; `None`, якщо папки немає.
- `pub fn move_open_tab(&mut self, tab_id: u64, index: usize) -> bool` — прибирає й вставляє на `index.min(len)`; активну не змінює.
- `pub fn store_tab(&mut self, tab_id: u64, container_id: u64, index: usize) -> bool` — якщо контейнера немає або вкладки немає серед відкритих → false. Прибирає з `tabs`, вставляє `StoredTab` у `container.tabs` на `index.min(len)`, `collapsed=false`; якщо активна — наступна права, інакше ліва, інакше `None`.
- `pub fn open_stored(&mut self, stored_id: u64, open_index: usize) -> bool` — знаходить у будь-якому контейнері; прибирає звідти, вставляє `TabEntry` у відкриті на `open_index.min(len)`, `active=Some(id)`. Повертає false, якщо id немає.
- `pub fn move_stored_tab(&mut self, stored_id: u64, target_container_id: u64, index: usize) -> bool` — видаляє з поточного контейнера, вставляє в цільовий на `index.min(len)`, цільовий `collapsed=false`.
- `pub fn delete_stored(&mut self, stored_id: u64) -> bool`, `pub fn stored_tab(&self, id: u64) -> Option<&StoredTab>`, `pub fn stored_in(&self, container_id: u64) -> &[StoredTab]` (порожній slice, якщо папки немає).
- `pub fn stored_location(&self, stored_id: u64) -> Option<(u64, usize)>` (container_id, index) — знадобиться Task 2.
- `remove_container(&mut self, id: u64) -> Option<Vec<u64>>` — повертає id видалених відкладених вкладок; останню папку не видаляє; `tabs`/`active` не змінює.
- `move_container` — просто переставляє `Container` у `containers`, без перегрупування вкладок.
- `visible_tab_ids` більше не потрібен: `next`/`prev`/`select_shortcut` працюють по `self.tabs`.
- `container_of_open_fallback_for_test` з тесту не додавати — виправити тест на `containers()[0].id`.

- [ ] **Step 4: Запустити тести моделі**

Run: `cargo test --release --lib tabs::`
Expected: PASS усі тести `tabs::tests`.

- [ ] **Step 5: Написати failing-тести сесії та міграції в `src/session.rs`**

```rust
#[test]
fn new_format_roundtrip_keeps_open_stored_active_and_pause() {
    let dir = crate::test_dir("session-open-stored");
    let path = dir.join("session.json");
    let session = SessionState {
        tabs: vec![],
        containers: vec![SessionContainer {
            name: "Робота".into(),
            collapsed: true,
            tabs: vec![SessionTab { url: "https://stored/".into(), paused: false, title: "Stored".into() }],
        }],
        open: vec![
            SessionTab { url: "https://open/".into(), paused: true, title: String::new() },
            SessionTab { url: String::new(), paused: false, title: String::new() },
        ],
        active: 1,
    };
    session.save_to(&path).unwrap();
    let raw = std::fs::read_to_string(&path).unwrap();
    assert!(raw.contains("\"open\""));
    assert!(raw.contains("\"Stored\""));
    assert_eq!(SessionState::load_from(&path), session);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn old_containers_migrate_to_open_tabs_plus_stored_copies() {
    let dir = crate::test_dir("session-migrate-containers");
    let path = dir.join("session.json");
    std::fs::write(&path, r#"{"containers":[
        {"name":"A","collapsed":true,"tabs":[{"url":"https://a/","paused":true}]},
        {"name":"B","tabs":[{"url":"https://b/"},{"url":"https://c/"}]}
    ],"active":2}"#).unwrap();
    let s = SessionState::load_from(&path);
    assert_eq!(s.open.iter().map(|t| t.url.as_str()).collect::<Vec<_>>(), vec!["https://a/", "https://b/", "https://c/"]);
    assert!(s.open[0].paused);
    assert_eq!(s.active, 2);
    assert_eq!(s.containers.len(), 2);
    assert!(s.containers[0].collapsed);
    assert_eq!(s.containers[0].tabs.len(), 1);
    assert_eq!(s.containers[1].tabs.len(), 2);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn flat_legacy_session_becomes_open_tabs_without_container_copies() {
    let dir = crate::test_dir("session-migrate-flat");
    let path = dir.join("session.json");
    std::fs::write(&path, r#"{"tabs":[{"url":"https://a/","paused":true},{"url":"https://b/"}],"active":1}"#).unwrap();
    let s = SessionState::load_from(&path);
    assert_eq!(s.open.len(), 2);
    assert!(s.open[0].paused);
    assert_eq!(s.active, 1);
    assert!(s.containers.is_empty());
    assert_eq!(s.total_tabs(), 2);
    let _ = std::fs::remove_dir_all(dir);
}
```

Також адаптувати `missing_and_corrupt_files_give_empty_session`, `active_is_clamped_*` (активний індекс затискається до `open.len()`), `save_load_roundtrip` під нові поля.

- [ ] **Step 6: Запустити failing-тести сесії**

Run: `cargo test --release --lib session::`
Expected: FAIL (немає поля `open`/`title` або неправильна міграція).

- [ ] **Step 7: Реалізувати `src/session.rs`**

- `SessionTab { url: String, paused: bool, title: String }` з `#[serde(default)]` на полях.
- `SessionContainer { name, collapsed, tabs: Vec<SessionTab> }`.
- `SessionState { tabs: Vec<SessionTab>` (legacy, `skip_serializing_if = "Vec::is_empty"`), `containers`, `open: Vec<SessionTab>`, `active: usize }`.
- `load_from`: десеріалізувати через приватну `RawSession { tabs, containers, open: Option<Vec<SessionTab>>, active }` (усі поля `#[serde(default)]`). Якщо `open` = None: якщо `containers` непорожні → `open` = конкатенація `c.tabs` у порядку контейнерів (з `paused`), а `containers` лишити з цими ж вкладками як відкладеними (`paused=false` у збережених копіях, `title` порожній); якщо контейнерів немає → `open = tabs`, `containers = []`. Якщо `open` = Some → `tabs = []`, взяти `open`; у контейнерах примусово `paused=false`. `active` затиснути до `open.len().saturating_sub(1)` (0 при порожньому).
- `total_tabs = open.len() + сума довжин container.tabs`; `is_empty = total_tabs == 0`; `running`/`paused` рахують лише `open`.
- `save_to` без змін (атомарний JSON).

- [ ] **Step 8: Запустити тести сесії**

Run: `cargo test --release --lib session::`
Expected: PASS.

- [ ] **Step 9: Додати `TabAction`s і верхню стрічку без drag**

`src/ui/mod.rs`:
- `pub mod tab_bar;` і `pub use dock::show_sidebar;` (замінити `pub use dock::tab_strip;`).
- `UiAction`: прибрати `NewTabIn`, `MoveTab`, `MoveTabTo`; додати:
  - `OpenStored(u64, usize)` — відкрити відкладену на позицію стрічки (клік у сайдбарі передає `usize::MAX` = в кінець) й активувати;
  - `DeleteStoredTab(u64)`;
  - `StoreTab(u64, u64, usize)` — відкрита вкладка → контейнер на позицію;
  - `SaveActiveTabTo(u64)` — активну відкриту вкладинку в кінець контейнера;
  - `MoveStoredTab(u64, u64, usize)` — для «Перемістити до…» з контекстного меню.
- Поки прибрати `DockDrag`/`DockDragItem`/`dock_drag` з `UiState` (Task 2 поверне нові типи).

`src/ui/tab_bar.rs`: створити `pub const TAB_BAR_HEIGHT: f32 = 40.0;` та
`pub fn show(ui: &mut Ui, tabs: &TabList, active: Option<u64>, paused: &HashSet<u64>, actions: &mut Vec<UiAction>)`.
- `Panel::top("dockie_tab_bar").exact_size(TAB_BAR_HEIGHT)` з фоном `BG_DEEP`, відступом `Margin::symmetric(10, 0)` і тонкою лінією знизу; викликати в `app::redraw` **до** `ui::toolbar`.
- Горизонтальна стрічка з `ScrollArea::horizontal().id_salt("dockie_top_tabs_scroll").auto_shrink([false, false])`; висота вкладки 34, ширина `((available - plus_width) / n).clamp(72.0, 220.0)` (для `n = tabs.len().max(1)`), відступ між вкладками 4; після стрічки кнопка «+» (32×32, іконка хрестика-плюса, підказка «Нова вкладка (Ctrl+T)», `UiAction::NewTab`).
- Вкладка: акцентна смужка `theme::container_accent(tab.id)` ліворуч, крапка статусу (зелена/бурштинова як у старому `container_tab`), назва `tab_title` через `truncate_with_ellipsis(&title, 22)`, хрестик на активній/при hover; клік — `ActivateTab` (якщо активна й paused → `ResumeTab`), середній клік/хрестик — `CloseTab`, `on_hover_text` з повною назвою. Контекстне меню: Призупинити/Продовжити, Перезапустити (скинути кеш), Дублювати, якщо є контейнери — підменю «Зберегти в контейнер →» з `StoreTab(tab.id, container.id, usize::MAX)`, розділювач, Закрити вкладку.
- Активна вкладка: `SURFACE_HI` + рамка `BORDER_STRONG`; hover: `SURFACE` + `BORDER`; неактивна: прозора. Радіус 8.

- [ ] **Step 10: Переписати `src/ui/dock.rs` на полиці відкладених вкладок (без drag)**

- Перейменувати `pub fn tab_strip(...)` на `pub fn show_sidebar(ui: &mut Ui, tabs: &TabList, renaming: &mut Option<ContainerRename>, actions: &mut Vec<UiAction>)` (без `paused` і drag до Task 2).
- Заголовок Ship + «+ папка» лишити. Для кожної папки: `folder_row` без кнопки `small_icon_button`; лічильник `count_pill(ui, container.tabs.len())`; шеврон/клік — `ToggleContainer`; подвійний? ні; контекстне меню папки: «Зберегти поточну вкладку» (`SaveActiveTabTo(container.id)`), «Перейменувати…», якщо папок > 1 — «Видалити папку». Пункт «Нова вкладка» прибрати.
- У розгорнутій папці рядки `stored_tab_row(ui, tab, actions)`: акцентна смужка за `theme::container_accent(tab.id)`, назва (fallback: url, інакше «Нова вкладка»), без крапки статусу; hover-підсвітка як у старій вкладці; хрестик при hover/active рядка → `DeleteStoredTab(tab.id)` (tooltip «Видалити з папки»); клік по рядку → `OpenStored(tab.id, usize::MAX)`; tooltip `"{title}\n{url}"`. Контекстне меню: «Відкрити» (`OpenStored(tab.id, usize::MAX)`), якщо є інші папки — «Перемістити до…» (`MoveStoredTab(tab.id, container.id, usize::MAX)`), розділювач, «Видалити з папки» (DANGER).
- Прибрати старі `handle_drag`, `tab_drop_plan`, `container_drop_plan`, `draw_ghost`, `DockDrag` використання; тимчасово drag-логіки немає (Task 2).

- [ ] **Step 11: Оновити `src/app.rs` під нову модель і сесію**

- `use dockie::tabs::{TabEntry, TabList}` (за потреби `StoredTab`); `use dockie::session::{SessionContainer, SessionState, SessionTab}`.
- Нові/оновлені методи (точні сигнатури):
  - `fn create_tab_at(&mut self, index: usize, url: Url, title: &str) -> Option<u64>` — для `pages::internal_page(url.as_str())` створює внутрішню вкладку через `tabs.open_at(index, page.title(), page.url())` + `pages.reset_view`; для звичайного URL створює WebView і `tabs.open_at(index, title, shown)`, додає в `webviews`/`dirty_pages`; не активує.
  - `fn open_tab_at(&mut self, index: usize, url: Url, title: &str) -> Option<u64>` — `create_tab_at` + `activate_tab`.
  - `fn open_tab(&mut self, url: Url, title: &str) -> Option<u64>` — `open_tab_at(usize::MAX, …)`.
  - `fn open_new_tab(&mut self) -> Option<u64>` / `fn open_new_tab_at(&mut self, index: usize) -> Option<u64>` — формують стартовий URL і викликають `open_tab_at`; `open_new_tab_in`, `open_tab_in`, `open_internal_tab_in`, `create_internal_tab_in` прибрати, усі виклики замінити.
  - `fn open_internal_tab(&mut self, page: InternalPage) -> Option<u64>` — `create_tab_at(usize::MAX, Url::parse(page.url())?, page.title())` + `activate_tab`.
  - `fn store_open_tab(&mut self, tab_id: u64, container_id: u64, index: usize)` — `tabs.store_tab(...)`; прибрати `webviews.remove(&tab_id)`, `dirty_pages`, `dialogs`, `paused_tabs`; якщо `tabs.active_id().is_some()` → `after_active_tab_changed()`, інакше `open_new_tab()`; `drop(removed)`; `save_session` уже викликається в `after_active_tab_changed`/`open_new_tab`.
  - `fn open_stored_tab(&mut self, stored_id: u64, open_index: usize)` — взяти `stored = tabs.stored_tab(stored_id).cloned()?`; `tabs.open_stored(stored_id, open_index)`; далі для відкритої вкладки з тим самим `tab_id`: якщо `url.is_empty()` — згенерувати стартовий URL, створити WebView, `set_title("Нова вкладка")`, `set_url("")`; якщо `internal_page(&url)` — `pages.reset_view`; інакше `Url::parse` + WebViewBuilder + `webviews.insert(tab_id, …)`, `dirty_pages.insert(tab_id)`; потім `activate_tab(tab_id)`. (WebView створюється з тими самими `pixels_per_point`/`delegate`/`user_content_manager`, що й у `create_tab_at`.)
  - `fn move_stored_tab_to(&mut self, tab_id, container_id, index)` — `tabs.move_stored_tab`, `save_session`, redraw.
  - `fn delete_stored_tab(&mut self, tab_id)` — `tabs.delete_stored`, `save_session`, redraw.
  - `delete_container` — більше не чіпає webviews/paused/dialogs; `let Some(_removed) = self.tabs.remove_container(container_id) else { return; }; save_session(); redraw();`. (Відкладені вкладки не мають WebView.)
  - `duplicate_tab` — прибрати `container`; `open_new_tab()`/`open_internal_tab(page)`/`open_tab(parsed, &title)` (усі в кінець стрічки).
  - `move_tab_to_container`/`move_tab_to_index` прибрати; `UiAction::StoreTab` → `store_open_tab`, `SaveActiveTabTo` → якщо є активна, `store_open_tab(active, container_id, usize::MAX)`.
- `save_session`: `open` = `tabs.tabs()` → `SessionTab { url, paused: paused_tabs.contains(&id), title: String::new() }`; `containers` = для кожного контейнера `tabs: stored_in(id).iter().map(|t| SessionTab { url, paused: false, title })`; `active = tabs.active_index().unwrap_or(0)`; `tabs: vec![]`.
- `restore_session`: спершу створити всі контейнери з saved `name` (з міграцією «Загальна»/«Нова папка» як зараз) і наповнити `container.tabs` через новий метод `tabs.add_stored(container_id, title, url)` (додати в `TabList` як публічний: повертає `Option<u64>`, не змінює active; id з того ж лічильника) — або через `store_tab` не можна (немає відкритих), тому додати `pub fn add_stored(&mut self, container_id: u64, title, url) -> Option<u64>` у `tabs.rs` і тест. Потім відкрити `session.open` через `create_tab_at(usize::MAX, …)` (без активації): порожній url → `open_new_tab_at(usize::MAX)`? він активує; краще `create_start_tab_at` або дозволити `create_tab_at` з `start_page::is_start_url`; для простоти: для порожнього url сформувати стартовий URL і викликати `create_tab_at`, ставити paused у `paused_tabs`, збирати id; для внутрішніх/веб — так само. Після циклу: якщо жодної відкритої не створено → повернути `false` (Running::new відкриє нову стартову, контейнери вже відновлені); інакше активувати `opened[session.active.min(len-1)]`, відновити `paused_tabs` для нього/інших, `reapply_collapsed_containers`, `refresh_start_pages`, `save_session`, `true`.
- `Running::new`: якщо `!prefs.restore_session || !running.restore_session()` → `running.open_new_tab()` (без змін).
- `UiAction` match: оновити під нові варіанти; `NewTabIn`, `MoveTab`, `MoveTabTo` прибрати.
- `redraw`: викликати `ui::tab_bar::show(...)` перед `ui::toolbar(...)`; `ui::tab_bar::show` завжди (навіть зі згорнутим сайдбаром). Виклик сайдбара: `if !prefs.sidebar_collapsed { ui::show_sidebar(ui_root, tabs, &mut ui.renaming_container, &mut actions); }`.
- Тест `reapply_collapsed_containers` в `app.rs` оновити: створити `TabList::new()`, `create_container("Згорнута")`, `open("T","")` (відкрита вкладка не в контейнері), згорнути контейнер, `reapply...` → collapsed лишається true.

- [ ] **Step 12: Зібрати й прогнати всі тести**

Run: `cargo test --release --lib` і `cargo test --release --bin dockie`
Expected: усі тести PASS; `cargo build --release` без попереджень.

- [ ] **Step 13: Швидка ручна перевірка Task 1 (release, тимчасовий профіль)**

Запустити з тимчасовим `DOCKIE_DATA_DIR`, відкрити 2-3 вкладки, перевірити стрічку зверху, «+», закриття, клік по папці/відкладанню через контекстне меню, відкриття відкладкої кліком, згортання сайдбара, перезапуск із відновленням сесії.

- [ ] **Step 14: Commit**

```bash
git add src/tabs.rs src/session.rs src/ui/mod.rs src/ui/tab_bar.rs src/ui/dock.rs src/app.rs
git commit -m "Move tabs to a top tab strip with container shelves"
```

---

### Task 2: Перетягування (drag-and-drop) між стрічкою та полицями

**Files:**
- Modify: `src/ui/mod.rs`
- Modify: `src/ui/tab_bar.rs`
- Modify: `src/ui/dock.rs`
- Modify: `src/app.rs`

**Interfaces:**
- Consumes: `TabList::{move_open_tab, store_tab, open_stored, move_stored_tab, move_container, stored_location, stored_tab}` з Task 1; `show_sidebar` і `tab_bar::show` з Task 1.
- Produces:
  - `pub enum DockDragItem { OpenTab(u64), StoredTab(u64), Container(u64) }`, `pub struct DockDrag { pub item: Option<DockDragItem> }`, `UiState.dock_drag`.
  - `UiAction::MoveOpenTab(u64, usize)`, `UiAction::MoveContainer(u64, usize)` (додати; `StoreTab`/`MoveStoredTab`/`OpenStored(u64, usize)` уже є).
  - `tab_bar::show(..., drag: &mut DockDrag, sidebar_visible: bool, actions)` і `dock::show_sidebar(..., drag: &mut DockDrag, actions)`.
  - `pub(crate) fn horizontal_drop_index(rects: &[Rect], pointer_x: f32, dragged_index: Option<usize>) -> usize` у `tab_bar.rs` (чиста геометрія, тестується).
  - `pub(crate) fn draw_drag_ghost(ui: &Ui, tabs: &TabList, item: DockDragItem, pointer: egui::Pos2)` у `ui/mod.rs` (перенести з `dock.rs`).

- [ ] **Step 1: Написати failing-тести геометрії вставки в `src/ui/tab_bar.rs`**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, Rect};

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
        assert_eq!(horizontal_drop_index(&r, 1.0, None), 0);
        assert_eq!(horizontal_drop_index(&r, 51.0, None), 0);
        assert_eq!(horizontal_drop_index(&r, 103.0, None), 1);
        assert_eq!(horizontal_drop_index(&r, 155.0, None), 1);
        assert_eq!(horizontal_drop_index(&r, 207.0, None), 2);
        assert_eq!(horizontal_drop_index(&r, 400.0, None), 3);
    }

    #[test]
    fn drop_index_adjusts_when_dragging_right_or_left() {
        let r = rects();
        // Тягнемо праву вкладку (index 2) вліво перед першу.
        assert_eq!(horizontal_drop_index(&r, 10.0, Some(2)), 0);
        // Тягнемо ліву (index 0) вправо в кінець: сирий слот 3 стає 2.
        assert_eq!(horizontal_drop_index(&r, 400.0, Some(0)), 2);
        // Тягнемо середню (index 1) на власне місце.
        assert_eq!(horizontal_drop_index(&r, 155.0, Some(1)), 1);
    }
}
```

- [ ] **Step 2: Запустити тести й переконатися, що вони падають**

Run: `cargo test --release --bin dockie tab_bar::tests`
Expected: FAIL (немає `horizontal_drop_index`).

- [ ] **Step 3: Реалізувати drag-типи, ghost і геометрію**

- `src/ui/mod.rs`: повернути `DockDrag { item: Option<DockDragItem> }` і поле `dock_drag` у `UiState`; `DockDragItem::{OpenTab(u64), StoredTab(u64), Container(u64)}`; додати `MoveOpenTab(u64, usize)`, `MoveContainer(u64, usize)` до `UiAction`.
- `horizontal_drop_index`: `let raw = rects.iter().filter(|r| r.center().x < pointer_x).count(); let index = match dragged_index { Some(src) if src < raw => raw - 1, _ => raw }; index.min(rects.len().saturating_sub(dragged_index.is_some() as usize))` (семантика: індекс після видалення перетягуваної вкладки; для `None` — 0..=len).
- `draw_drag_ghost`: перенести стару функцію з `dock.rs`, замінивши `DockDragItem::Tab` на `StoredTab`/`OpenTab` (назва з `tabs.get(id)` або `tabs.stored_tab(id)`, акцент `theme::container_accent(id)`), `Container` без змін.
- `app::redraw`: передати `&mut ui.dock_drag` у `tab_bar::show` (`sidebar_visible = !prefs.sidebar_collapsed`) і `show_sidebar`; `UiAction::MoveOpenTab(id, index)` → `if tabs.move_open_tab(...) { save_session; redraw }` (створити метод `move_open_tab`); `UiAction::MoveContainer` → наявний `move_container`.

- [ ] **Step 4: Запустити тести геометрії**

Run: `cargo test --release --bin dockie tab_bar::tests`
Expected: PASS.

- [ ] **Step 5: Реалізувати drag у верхній стрічці (`src/ui/tab_bar.rs`)**

- Кожна вкладка `Sense::click_and_drag()`; на `response.drag_started()` → `drag.item = Some(DockDragItem::OpenTab(tab.id))`.
- Якщо `drag.item` = Some і є pointer:
  - Малювати ghost один раз: `draw_drag_ghost(ui, tabs, item, pointer)` (для всіх типів; якщо drag почався в сайдбарі цього ж кадру — з'явиться наступного, це ок).
  - Якщо pointer у зоні стрічки (y у межах rect панелі + 8px) і item = `OpenTab(src)` або `StoredTab(_)`:
    - `rects` вкладок у порядку `tabs.tabs()`; `dragged_index = OpenTab` → `tabs.index_of(src)`; для `StoredTab` → `None`.
    - Обчислити `index = horizontal_drop_index(&rects, pointer.x, dragged_index)`; намалювати вертикальну лінію `ACCENT` у відповідному проміжку (перед першою / між / після останньої).
    - На `primary_released` (перевіряти `ui.input(|i| i.pointer.any_released())` або `!primary_down`): якщо `OpenTab` і `drag.item` ще Some → `actions.push(MoveOpenTab(src, index))`, `drag.item = None`; якщо `StoredTab(id)` → `actions.push(OpenStored(id, index))` (клік у сайдбарі передає `usize::MAX`) і `drag.item = None`.
    - `Escape` → `drag.item = None` (без action).
  - Якщо item = `OpenTab`/`StoredTab`/`Container` і `primary_down` false, а pointer **не** в зоні стрічки:
    - Нічого не робити, якщо `sidebar_visible` (сайдбар обробить відпускання цього ж кадру, бо малюється після стрічки).
    - Якщо `!sidebar_visible` → `drag.item = None` (скасування).
- Кнопка «+»: `Sense::click()`, НЕ починає drag; клік → `NewTab`.
- Переконатися, що клік по вкладці не спрацьовує після drag (egui `response.clicked()` сам це гарантує).

- [ ] **Step 6: Реалізувати drag у сайдбарі (`src/ui/dock.rs`)**

- Повернути параметр `drag: &mut DockDrag` у `show_sidebar`; у рядку папки `drag_started()` → `DockDragItem::Container(container.id)`; у рядку відкладеної вкладки `Sense::click_and_drag()` і `drag_started()` → `DockDragItem::StoredTab(tab.id)`.
- Всередині `ScrollArea` зібрати `headers`, `blocks`, `tab_rects` (як у старому коді, але для `container.tabs`); викликати `handle_drag(ui, tabs, drag, &headers, &blocks, &tab_rects, actions)`.
- `handle_drag`:
  - Якщо item Some: pointer/primary_down/Escape; `sidebar = ui.max_rect()` (область панелі/скролу; для перевірки «pointer у сайдбарі» достатньо `pointer.x <= sidebar.right() + 12.0` і `pointer.x >= sidebar.left() - 12.0`; для OpenTab/StoredTab/Container).
  - Плани:
    - `OpenTab(tab_id)` над заголовком папки → `Indicator::Rect(header_rect)`, `UiAction::StoreTab(tab_id, container_id, container.tabs.len())`; над блоком розгорнутої папки → лінія між відкладеними вкладками за `pointer.y` (як старий `tab_drop_plan` для чужої вкладки), `StoreTab(tab_id, container_id, index)`.
    - `StoredTab(tab_id)` над заголовком папки → індекс `target.tabs.len()` (якщо цільова = джерельна і `source_pos < index`, `index -= 1`), `MoveStoredTab(tab_id, target, index)`; над блоком → обчислити слот за `pointer.y` серед `tab_rects` цільової папки, скоригувати на `source_pos`, `MoveStoredTab`; якщо pointer поза сайдбаром — плану немає (верхня стрічка вже могла обробити StoredTab→OpenStored і очистити drag).
    - `Container(container_id)` — стара логіка `container_drop_plan` → `MoveContainer(container_id, index)`.
  - Малювати індикатор (лінія/рамка) як раніше; ghost НЕ малювати тут (його малює tab_bar).
  - На `escape || !primary_down`: якщо не escape і є plan → `actions.push(plan.action)`; `drag.item = None`.
- Якщо `drag.item = OpenTab` і pointer над сайдбаром, верхня стрічка не мала б очищати drag (див. крок 5); сайдбар завершить дію.

- [ ] **Step 7: Оновити `app.rs` під нові drag-дії**

- `UiAction::OpenStored(id, index)` → `open_stored_tab(id, index)` (для кліку в сайдбарі `usize::MAX`); `MoveOpenTab`/`MoveContainer`/`StoreTab`/`MoveStoredTab`, `SaveActiveTabTo` — реалізувати/перевірити; після кожної зміни `save_session()` і `request_redraw()`.
- Перевірити, що `store_open_tab` при `tabs.active_id() == None` відкриває нову стартову (не exit).

- [ ] **Step 8: Зібрати й прогнати всі тести**

Run: `cargo test --release --lib` і `cargo test --release --bin dockie`; `cargo build --release`
Expected: PASS, без попереджень.

- [ ] **Step 9: Ручна перевірка drag-and-drop у release**

Перевірити: перетягування вкладок у стрічці (вліво/вправо, на своє місце), перетягування відкритої вкладки на заголовок згорнутої папки (папка розгортається, вкладка зникає зі стрічки, WebView звільнено), на порожню папку, між відкладеними вкладками; клік по відкладеній відкриває зверху; перетягування відкладенoї в стрічку на позицію й активує; перетягування відкладенoї між папками; перетягування папки; `Esc` під час drag скасовує; drag при згорнутому сайдбарі працює лише в межах стрічки; відкладання останньої (призупиненої) вкладки відкриває нову стартову; відкладання стартової вкладки та `dockie://settings`, відкриття їх із папки й після перезапуску; перезапуск відновлює сесію.

- [ ] **Step 10: Commit**

```bash
git add src/ui/mod.rs src/ui/tab_bar.rs src/ui/dock.rs src/app.rs
git commit -m "Add drag and drop between top tabs and container shelves"
```

---

### Task 3: Фінальна перевірка, міграція та push

**Files:**
- Verify: `src/tabs.rs`, `src/session.rs`, `src/ui/mod.rs`, `src/ui/tab_bar.rs`, `src/ui/dock.rs`, `src/app.rs`
- Fix only if checks find issues.

- [ ] **Step 1: Повний прогін тестів і release-збірка**

Run: `cargo test --release --lib`, `cargo test --release --bin dockie`, `cargo build --release`
Expected: усі PASS, без попереджень.

- [ ] **Step 2: Перевірка міграції старої сесії на тимчасовому профілі**

Створити `C:\Temp\opencode\dockie-migrate\session.json` зі старим форматом (2 контейнери, один згорнутий, пауза, active), запустити release з `DOCKIE_DATA_DIR`, переконатися: усі вкладки відкриті зверху, активна правильна, пауза збережена, папки містять копії, згорнутість збережена. Потім перевірити новий `session.json` після збереження (є `open`).

- [ ] **Step 3: Перевірка плаского legacy й реального профілю**

Тимчасовий профіль із `{"tabs":[...],"active":...}` (без контейнерів) → вкладки зверху, у папці `container 1` порожньо (без дублів). Після завершення перевірок закрити тимчасовий інстанс і запустити реальний профіль через ярлик; переконатися, що сесія відновлена й стрічка/папки працюють.

- [ ] **Step 4: Коміт виправлень (якщо були) і push**

```bash
git add -u
git commit -m "Fix edge cases in top tabs and stored tabs" # лише якщо є зміни
git push origin main
```

Не додавати `docs/superpowers/plans/2026-12-28-sidebar-containers.md` (сторонній файл).
