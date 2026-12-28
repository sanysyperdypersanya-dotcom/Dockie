# Мінімальний ad blocker — план реалізації

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Додати в Dockie локальний мережевий блокатор реклами/трекерів із перемикачем, лічильником і `filters.txt`.

**Architecture:** Чистий парсер/матчер правил у `src/adblock.rs` (lib). `Delegate` у `engine.rs` ділить `Rc<RefCell<BlockerShared>>` з `Running` і в `load_web_resource` скасовує заблоковані підзапити. UI: щит із лічильником і поповер у тулбарі + картка в Налаштуваннях.

**Tech Stack:** Rust 2024, Servo 0.9 (`WebResourceLoad`/`WebResourceResponse`), egui 0.34, serde/serde_json, `url`; без нових залежностей.

**Spec:** `docs/superpowers/specs/2026-12-28-dockie-minimal-adblock-design.md`

## Global Constraints

- Без нових крейтів у `Cargo.toml`.
- Українська локалізація; палітра/стиль `src/ui/theme.rs`; без важких анімацій.
- Ніколи не блокувати головний документ (`is_for_main_frame`) і не-http(s) схеми.
- Дані й фільтри лише локально; без мережевих оновлень списків.
- Проміжні коміти лише на зеленому стані (`cargo test --release --lib` і `cargo test --release --bin dockie`).
- Не чіпати сторонній `docs/superpowers/plans/2026-12-28-sidebar-containers.md`.

## Review Focus

- Головна навігація на URL, схожий на рекламний (наприклад, клік по `doubleclick.net`), ніколи не блокується — лише підзапити.
- Вимкнення перемикача одразу пропускає всі нові запити без перезапуску; лічильник активної сторінки скидається на новому документі й не переноситься між сайтами.
- Пошкоджені/непідтримувані рядки `filters.txt` (BOM, CRLF, `$`-опції, пробіли, коментарі) не ламають парсер і не вимикають вбудовані правила; відсутній файл створюється, наявний не перезаписується.
- Винятки `@@` перекривають блокування; `||domain^` не матчить суфіксні хитрощі (`notdoubleclick.net`); `data:`/`file:`/`dockie:` ніколи не блокуються.
- «Відкрити filters.txt» не відкриває консоль; «Перевантажити фільтри» оновлює правила без скидання лічильників/перемикача; `adblock_enabled` зберігається між запусками, старі `prefs.json` отримують `true`.

---

### Task 1: Ядро фільтрів і налаштування

**Files:**
- Create: `src/adblock.rs`
- Modify: `src/lib.rs` (додати `pub mod adblock;`)
- Modify: `src/prefs.rs`

**Interfaces:**
- Consumes: `url::Url`, `serde` (уже є).
- Produces:
  - `pub const FILTERS_FILE: &str = "filters.txt";`
  - `pub const BUILTIN_RULES: &str = ...;` (вбудований список)
  - `#[derive(Clone, Debug, Default)] pub struct AdBlocker`
  - `AdBlocker::load(data_dir: &Path, enabled: bool) -> (AdBlocker, Option<String>)` — гарантує існування `filters.txt`, читає його, повертає блокер + попередження (None якщо все ок).
  - `AdBlocker::from_rules(enabled: bool, builtin: &str, user: &str) -> Self`
  - `AdBlocker::{should_block, should_block_request, enabled, set_enabled, rule_count}`
  - `pub fn should_block_request(blocker: &AdBlocker, is_main_frame: bool, url: &Url) -> bool`
  - `pub fn ensure_filters_file(data_dir: &Path) -> io::Result<PathBuf>`
  - `Prefs.adblock_enabled: bool` (default `true`).

- [ ] **Step 1: Написати failing-тести в `src/adblock.rs`**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use url::Url;

    fn url(s: &str) -> Url { Url::parse(s).unwrap() }
    fn blocker(builtin: &str, user: &str) -> AdBlocker {
        AdBlocker::from_rules(true, builtin, user)
    }

    #[test]
    fn domain_anchor_matches_domain_and_subdomains_but_not_suffix_tricks() {
        let b = blocker("||doubleclick.net^", "");
        assert!(b.should_block(&url("https://doubleclick.net/ad.js")));
        assert!(b.should_block(&url("https://stats.g.doubleclick.net/x")));
        assert!(!b.should_block(&url("https://notdoubleclick.net/x")));
        assert!(!b.should_block(&url("https://example.com/?u=doubleclick.net")));
    }

    #[test]
    fn substring_path_rules_and_case_insensitivity() {
        let b = blocker("/pagead/", "");
        assert!(b.should_block(&url("https://example.com/PAGEAD/js/x.js")));
        assert!(!b.should_block(&url("https://example.com/page/ads")));
    }

    #[test]
    fn exceptions_override_builtin_and_user_rules() {
        let b = blocker("||doubleclick.net^", "@@||doubleclick.net^\n/pagead/");
        assert!(!b.should_block(&url("https://doubleclick.net/ad.js")));
        assert!(b.should_block(&url("https://example.com/pagead/x")));
        assert_eq!(b.rule_count(), 3); // 2 rules + 1 exception
    }

    #[test]
    fn comments_blank_and_unsupported_lines_are_ignored() {
        let b = blocker("! comment\n# comment\n||ads.example^\nbad line with spaces\n||example.com##.banner\n||x.com^$third-party\n", "");
        assert!(b.should_block(&url("https://ads.example/a")));
        assert_eq!(b.rule_count(), 1);
    }

    #[test]
    fn disabled_and_non_http_schemes_never_block() {
        let mut b = blocker("||example.com^", "");
        assert!(b.should_block(&url("https://example.com/x")));
        b.set_enabled(false);
        assert!(!b.should_block(&url("https://example.com/x")));
        b.set_enabled(true);
        assert!(!b.should_block(&url("file:///C:/example.com/x")));
        assert!(!b.should_block(&url("dockie://settings")));
        assert!(!b.should_block(&url("data:text/html,example.com")));
    }

    #[test]
    fn main_frame_is_never_blocked_request_helper() {
        let b = blocker("||doubleclick.net^", "");
        let ad = url("https://doubleclick.net/landing");
        assert!(!should_block_request(&b, true, &ad));
        assert!(should_block_request(&b, false, &ad));
    }

    #[test]
    fn builtin_rules_block_known_ad_hosts_and_allow_normal_sites() {
        let b = blocker(BUILTIN_RULES, "");
        assert!(b.should_block(&url("https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js")));
        assert!(b.should_block(&url("https://ad.doubleclick.net/ddm/x")));
        assert!(!b.should_block(&url("https://example.com/")));
        assert!(!b.should_block(&url("https://github.com/")));
    }

    #[test]
    fn filters_file_is_created_with_template_and_not_overwritten() {
        let dir = crate::test_dir("adblock-create");
        let path = ensure_filters_file(&dir).unwrap();
        assert_eq!(path, dir.join(FILTERS_FILE));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("||example.com^"));
        std::fs::write(&path, "||custom.test^\r\n").unwrap();
        ensure_filters_file(&dir).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "||custom.test^\r\n");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn load_reads_user_file_with_bom_and_combines_builtin() {
        let dir = crate::test_dir("adblock-load");
        std::fs::write(
            dir.join(FILTERS_FILE),
            "\u{feff}||custom.test^\r\n@@||allowed.test^\r\n/ads.js\r\n",
        )
        .unwrap();
        let (b, warning) = AdBlocker::load(&dir, true);
        assert!(warning.is_none());
        assert!(b.should_block(&url("https://custom.test/a")));
        assert!(b.should_block(&url("https://site.example/ads.js")));
        assert!(b.should_block(&url("https://ad.doubleclick.net/x")));
        assert!(!b.should_block(&url("https://allowed.test/a")));
        assert!(b.rule_count() >= 3);
        let _ = std::fs::remove_dir_all(dir);
    }
}
```

- [ ] **Step 2: Запустити тести й переконатися, що вони падають**

Run: `cargo test --release --lib adblock::`
Expected: FAIL (немає модуля `adblock`/API).

- [ ] **Step 3: Реалізувати `src/adblock.rs` і підключити в `src/lib.rs`**

- `enum Rule { Domain(String), Substring(String) }`; `AdBlocker { enabled: bool, rules: Vec<Rule>, exceptions: Vec<Rule> }`.
- Парсер `parse_rules(text: &str, rules: &mut Vec<Rule>, exceptions: &mut Vec<Rule>)`:
  - прибрати `\u{feff}` на початку тексту, розбити по `\n`, trim кожного рядка (обробка CRLF);
  - ігнорувати порожні та рядки, що починаються з `!` або `#`;
  - `@@` на початку → exception (зняти префікс);
  - `||` на початку → domain-правило: зняти `||`, зняти кінцевий `^`; якщо порожньо, містить `/`, `*`, `$`, пробіли або невалідні символи хосту (`a-z0-9.-`, без порожніх міток) → ігнорувати; інакше `Rule::Domain(lowercase)`;
  - інакше якщо рядок містить пробіли, `$`, `*` або `##`/`#@#` → ігнорувати; інакше `Rule::Substring(lowercase)`.
- `should_block(&self, url: &Url) -> bool`: `!enabled` → false; `scheme` не `http`/`https` → false; `host = url.host_str().unwrap_or("").to_ascii_lowercase()`, `full = url.as_str().to_ascii_lowercase()`; якщо будь-який exception матчить → false; якщо будь-яке rule матчить → true; domain матчить `host == d || host.ends_with(".{d}")`; substring матчить `full.contains(s)`.
- `should_block_request(blocker, is_main_frame, url) -> bool`: `!is_main_frame && blocker.should_block(url)`.
- `rule_count = rules.len() + exceptions.len()`.
- `BUILTIN_RULES`: курований перелік `||...^` (doubleclick.net, googlesyndication.com, googleadservices.com, google-analytics.com, googletagmanager.com, amazon-adsystem.com, criteo.com, criteo.net, taboola.com, outbrain.com, scorecardresearch.com, adnxs.com, adsrvr.org, pubmatic.com, rubiconproject.com, openx.net, casalemedia.com, quantserve.com, moatads.com, hotjar.com, mixpanel.com, adfox.ru, an.yandex.ru, yabs.yandex.ru, propellerads.com, popads.net, exoclick.com) + `/pagead/`, `/adservice/`, `/adsbygoogle.js`.
- `FILTERS_TEMPLATE` з UTF-8 коментарями-підказками (синтаксис, приклади закоментовані); `ensure_filters_file` створює теку й файл лише якщо відсутній (`OpenOptions::create_new` або перевірка `exists`; при гонці ігнорувати `AlreadyExists`).
- `AdBlocker::load`: `ensure_filters_file`; якщо помилка створення/читання → `from_rules(enabled, BUILTIN_RULES, "")` і `Some(format!(...))`; інакше `from_rules(enabled, BUILTIN_RULES, &text)` і `None`.

- [ ] **Step 4: Додати `adblock_enabled` у `src/prefs.rs` і тести**

- Поле `pub adblock_enabled: bool` (default `true`) у `Prefs` і `Prefs::default()`.
- Оновити тести: `defaults...` перевіряє `assert!(prefs.adblock_enabled)`; `partial_file_keeps_defaults...` перевіряє `assert!(prefs.adblock_enabled)` для `{"multiprocess": false}`; `save_load_roundtrip` додає поле (`adblock_enabled: false` або окремий тест на true/false); додати тест, що старий `prefs.json` без поля дає `true`.

- [ ] **Step 5: Запустити тести**

Run: `cargo test --release --lib`
Expected: PASS (усі lib-тести).

- [ ] **Step 6: Commit**

```bash
git add src/adblock.rs src/lib.rs src/prefs.rs
git commit -m "Add minimal adblock rule engine and pref"
```

---

### Task 2: Перехоплення запитів у Servo й інтеграція в app

**Files:**
- Modify: `src/engine.rs`
- Modify: `src/ui/mod.rs` (додати `UiAction::{SetAdblockEnabled(bool), OpenFiltersFile, ReloadFilters}`)
- Modify: `src/app.rs`

**Interfaces:**
- Consumes: `dockie::adblock::{AdBlocker, ensure_filters_file, should_block_request}`, `Prefs.adblock_enabled` (Task 1).
- Produces:
  - `engine::BlockerShared` з полями/методами (Task 3 розширить `rule_count`/`filters_warning`/`blocked_for`):
    - `pub blocker: AdBlocker`, `pub blocked_by_webview: HashMap<WebViewId, u64>`, `pub blocked_total: u64`
    - `pub fn new(data_dir: &Path, enabled: bool) -> Self`
    - `pub fn set_enabled(&mut self, enabled: bool)`
    - `pub fn reload(&mut self, data_dir: &Path)`
  - `Delegate::new(queue: EventQueue, blocker: Rc<RefCell<BlockerShared>>) -> Rc<Self>`
  - `EngineEvent::BlockedChanged(WebViewId)`
  - `Running.blocker: Rc<RefCell<BlockerShared>>` + методи `set_adblock_enabled(bool)`, `open_filters_file()`, `reload_filters()`
  - `UiAction::{SetAdblockEnabled(bool), OpenFiltersFile, ReloadFilters}` (споживаються в Task 3).

- [ ] **Step 1: Реалізувати `BlockerShared` і перехоплення в `src/engine.rs`**

- Імпорти: `std::cell::RefCell`, `std::collections::HashMap`, `std::path::Path`, `std::rc::Rc`, `dockie::adblock::{self, AdBlocker}`, `servo::{..., WebResourceLoad, WebResourceResponse}`.
- `BlockerShared::new(data_dir, enabled)`: `let (blocker, _warning) = adblock::load(data_dir, enabled);` (попередження і `rule_count` підключаються в Task 3).
- `reload(&mut self, data_dir)`: зберегти `enabled = self.blocker.enabled()`, викликати `adblock::load(data_dir, enabled)`, оновити `blocker` (лічильники не скидати).
- `Delegate` отримує `blocker: Rc<RefCell<BlockerShared>>`.
- `impl WebViewDelegate for Delegate` додати:
  ```rust
  fn load_web_resource(&self, webview: WebView, load: WebResourceLoad) {
      let request = load.request();
      let is_main_frame = request.is_for_main_frame;
      let url = request.url.clone().into_url();
      let (blocked, reset) = {
          let mut shared = self.blocker.borrow_mut();
          if is_main_frame {
              let previous = shared.blocked_by_webview.insert(webview.id(), 0).unwrap_or(0);
              (false, previous > 0)
          } else if adblock::should_block_request(&shared.blocker, false, &url) {
              *shared.blocked_by_webview.entry(webview.id()).or_insert(0) += 1;
              shared.blocked_total += 1;
              (true, true)
          } else {
              (false, false)
          }
      };
      if blocked {
          self.queue.push(EngineEvent::BlockedChanged(webview.id()));
          load.intercept(WebResourceResponse::new(url)).cancel();
      } else if reset {
          self.queue.push(EngineEvent::BlockedChanged(webview.id()));
      }
  }
  ```
- `EngineEvent::BlockedChanged(WebViewId)` додати у enum.

- [ ] **Step 2: Оновити `src/ui/mod.rs`**

- Додати `UiAction::SetAdblockEnabled(bool)`, `UiAction::OpenFiltersFile`, `UiAction::ReloadFilters` (без `ShieldUi`/`shield_open` — вони в Task 3).

- [ ] **Step 3: Інтегрувати в `src/app.rs`**

- Імпорт `std::cell::RefCell`, `crate::engine::BlockerShared`, `dockie::adblock`.
- `Running` має поле `blocker: Rc<RefCell<BlockerShared>>`.
- `Running::new`: після `let events = EventQueue::default();` (або до) створити:
  ```rust
  let blocker = Rc::new(RefCell::new(BlockerShared::new(&data_dir, prefs.adblock_enabled)));
  let delegate = Delegate::new(events.clone(), blocker.clone());
  ```
  і покласти `blocker` у `Running`.
- `handle_engine_event`: `EngineEvent::BlockedChanged(id) => { if self.tab_for_webview(id) == self.tabs.active_id() { self.needs_redraw = true; } }`.
- Методи `Running`:
  ```rust
  fn set_adblock_enabled(&mut self, enabled: bool) {
      self.prefs.adblock_enabled = enabled;
      self.save_prefs();
      self.blocker.borrow_mut().set_enabled(enabled);
      self.window.request_redraw();
  }
  fn open_filters_file(&mut self) {
      match adblock::ensure_filters_file(&self.data_dir) {
          Ok(path) => { if let Err(error) = open_in_default_app(&path) { log::warn!("could not open filters file {}: {error}", path.display()); } },
          Err(error) => log::warn!("could not create filters file: {error}"),
      }
  }
  fn reload_filters(&mut self) {
      self.blocker.borrow_mut().reload(&self.data_dir);
      self.window.request_redraw();
  }
  ```
- `handle_action`: `UiAction::SetAdblockEnabled(v) => self.set_adblock_enabled(v)`, `UiAction::OpenFiltersFile => self.open_filters_file()`, `UiAction::ReloadFilters => self.reload_filters()`.
- У Task 2 `ShieldUi`/`shield_open` ще не додаються; підготовка даних для UI і сама картка/поповер — у Task 3.

- [ ] **Step 4: Зібрати й прогнати тести**

Run: `cargo test --release --lib`, `cargo test --release --bin dockie`, `cargo build --release`
Expected: PASS, без попереджень.

- [ ] **Step 5: Швидка ручна перевірка engine (тимчасовий профіль)**

Створити локальний `C:\Temp\opencode\adtest.html` з `<script src="https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js"></script>` та `<img src="https://example.com/ok.png">` (або інший дозволений ресурс); запустити release з `RUST_LOG=warn,dockie=debug` і тимчасовим `DOCKIE_DATA_DIR`; переконатися в логах/поведінці, що заблокований запит не завантажується (напр., сторінка без помилки процесу, лічильник згодом перевіриться в Task 3). Переконатися, що `filters.txt` створено в теці даних.

- [ ] **Step 6: Commit**

```bash
git add src/engine.rs src/ui/mod.rs src/app.rs
git commit -m "Block ad requests in Servo delegate"
```

---

### Task 3: UI щита, поповер, Налаштування й фінальна перевірка

**Files:**
- Modify: `src/ui/mod.rs`
- Modify: `src/ui/pages.rs`
- Modify: `src/app.rs`

**Interfaces:**
- Consumes: `Running.blocker`, `UiAction::{SetAdblockEnabled, OpenFiltersFile, ReloadFilters}` (Task 2).
- Produces:
  - `engine::BlockerShared` розширюється: `pub rule_count: usize`, `pub filters_warning: Option<String>`, `pub fn blocked_for(&self, id: WebViewId) -> u64`; `new`/`reload` тепер зберігають `rule_count` і `filters_warning` з `adblock::load`.
  - `ui::ShieldUi` (поля нижче) і `UiState.shield_open: bool`.
  - `toolbar(..., shield: &ShieldUi, actions)`; `show_settings(..., shield: &ShieldUi, state, actions)`.
  - `ToolbarIcon::Shield`; іконка щита з числом; поповер під кнопкою.

- [ ] **Step 1: Розширити `BlockerShared` і додати `ShieldUi`, `shield_open`, `ToolbarIcon::Shield`**

- `src/engine.rs`: додати поля `rule_count: usize`, `filters_warning: Option<String>` і метод `pub fn blocked_for(&self, id: WebViewId) -> u64 { self.blocked_by_webview.get(&id).copied().unwrap_or(0) }`; `new`/`reload` зберігають `rule_count = blocker.rule_count()` і `filters_warning` з `adblock::load`.
- `src/ui/mod.rs`: `pub struct ShieldUi { pub enabled: bool, pub blocked_page: u64, pub blocked_total: u64, pub rule_count: usize, pub warning: Option<String>, pub site: String }`.
- `UiState` поле `pub shield_open: bool` (false).
- `ToolbarIcon::Shield`; намалювати контур щита (наприклад, `Shape::closed_line` з точок: верх-центр, верх-право, право-низ, низ-центр, ліво-низ, верх-ліво) кольором `color`; якщо `shield.blocked_page > 0`, маленький бейдж-число (`FontId::monospace(9.5)`, `ACCENT`) у правому нижньому куті кнопки.
- У `toolbar` додати параметр `shield: &ShieldUi`; після кнопки Reload вставити:
  ```rust
  let shield_button = toolbar_icon_button(ui, true, state.shield_open, &hint, ToolbarIcon::Shield);
  if shield_button.clicked() { state.shield_open = !state.shield_open; }
  ```
  де `hint` = `format!("Блокування реклами: {} на цій сторінці", shield.blocked_page)` або `"Блокування реклами вимкнено"`.
- Поповер: після кнопки щита (у тій самій `ui`) використати `egui::Popup::from_response(&shield_button).open_bool(&mut state.shield_open).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| { ... })` у рамці `Frame::new().fill(theme::SURFACE).stroke(Stroke::new(1.0, theme::BORDER)).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(14)).shadow(...)`, ширина ~300:
  - заголовок `shield.site` (15 px, `TEXT`), підзаголовок «Щити Dockie» або одразу перемикач;
  - `let mut enabled = shield.enabled; if ui.checkbox(&mut enabled, RichText::new("Блокувати рекламу і стеження").size(13.0)).changed() { actions.push(UiAction::SetAdblockEnabled(enabled)); }`
  - великий лічильник: `format!("{} заблоковано стеження, рекламу та інше", shield.blocked_page)` (16 px);
  - `hint`: `format!("Правил: {} (вбудовані + filters.txt)", shield.rule_count)`;
  - якщо `Some(warning)` — рядок `theme::DANGER` 11.5 px;
  - кнопки в ряд: `secondary_button`-подібні або `ui.button`: «Відкрити filters.txt» → `OpenFiltersFile`, «Перевантажити фільтри» → `ReloadFilters` (можна закрити поповер після натискання).
  - Внутрішні елементи не повинні закривати поповер (CloseOnClickOutside), `Esc`/клік поза ним закриває.

- [ ] **Step 2: Картка в Налаштуваннях (`src/ui/pages.rs`)**

- `show_settings(ui, prefs, data_dir, history_count, shield: &ShieldUi, state, actions)`; оновити виклик у `app.rs`.
- Додати картку «Блокування реклами» (після «Історія», перед «Продуктивність»):
  - `checkbox` «Блокувати рекламу і стеження» (із `prefs.adblock_enabled`), `changed()` → `SetAdblockEnabled`;
  - `hint`: `format!("Заблоковано за сесію: {}. Правил: {} (вбудовані + filters.txt).", shield.blocked_total, shield.rule_count)`;
  - якщо `Some(warning)` — `ui.label(RichText::new(warning).size(11.5).color(theme::DANGER))`;
  - кнопки `secondary_button(ui, "Відкрити filters.txt", true)` → `OpenFiltersFile`, `secondary_button(ui, "Перевантажити фільтри", true)` → `ReloadFilters`.

- [ ] **Step 3: Підготувати `ShieldUi` у `app::redraw` і передати в UI**

- Перед `gui.run(...)` обчислити `let shield = { let b = self.blocker.borrow(); let blocked_page = self.webviews.get(&active_tab).map(|wv| b.blocked_for(wv.id())).unwrap_or(0); let site = if current_url.is_empty() { "Нова вкладка".to_string() } else { Url::parse(&current_url).ok().and_then(|u| u.host_str().map(|h| h.to_string())).unwrap_or_else(|| current_url.clone()) }; ShieldUi { enabled: self.prefs.adblock_enabled, blocked_page, blocked_total: b.blocked_total, rule_count: b.rule_count, warning: b.filters_warning.clone(), site } };` (врахувати borrow checker: `current_url` уже String; обчислити до `gui.run`, передати `&shield` у `ui::toolbar` і `pages::show_settings`).
- `ui::toolbar(..., &shield, &mut actions)`; у `pages::show_settings(..., &shield, ...)`.

- [ ] **Step 4: Зібрати й прогнати всі тести**

Run: `cargo test --release --lib`, `cargo test --release --bin dockie`, `cargo build --release`
Expected: PASS, без попереджень.

- [ ] **Step 5: Ручна перевірка release (обов'язково)**

На тимчасовому профілі:
1. Відкрити локальний `adtest.html` із ресурсами на `pagead2.googlesyndication.com` та дозволеним `https://example.com/favicon.ico` (або іншим) — переконатися, що лічильник на щиті став >0, а дозволений ресурс не заблокований.
2. Вимкнути перемикач у поповері (або Налаштуваннях) → перезавантажити сторінку → лічильник 0 (запити не скасовуються).
3. Увімкнути назад; додати в `filters.txt` `||example.com/blocked-test^` (або `/blocked-test`) і правило-виняток `@@||pagead2.googlesyndication.com^`; натиснути «Перевантажити фільтри»; перевірити, що лічильник/правила змінилися відповідно (виняток дозволяє, нове правило блокує).
4. Перевірити кнопки «Відкрити filters.txt» (відкриває файл без консолі) і збереження `adblock_enabled` після перезапуску; перевірити, що старі `prefs.json` без поля працюють (default true).
5. Перевірити, що головна навігація на `https://example.com/` не блокується; `filters.txt` з BOM/CRLF/сміттям не ламає сторінку.

- [ ] **Step 6: Commit**

```bash
git add src/ui/mod.rs src/ui/pages.rs src/app.rs
git commit -m "Add shield toolbar popup and adblock settings"
```

---

### Task 4: Фінальна перевірка та push

**Files:** verify only.

- [ ] **Step 1: Повний прогін**

Run: `cargo test --release --lib`, `cargo test --release --bin dockie`, `cargo build --release`
Expected: PASS, без попереджень.

- [ ] **Step 2: Перевірка на реальному профілі**

Закрити тимчасові інстанси; запустити реальний профіль через ярлик; перевірити, що щит з'явився, `filters.txt` створено в `%APPDATA%\Dockie`, Google/інші сторінки відкриваються, лічильник працює. Залишити реальний профіль запущеним.

- [ ] **Step 3: Push**

```bash
git push origin main
```
Не додавати сторонній `docs/superpowers/plans/2026-12-28-sidebar-containers.md`.
