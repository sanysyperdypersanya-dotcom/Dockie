# План: браузер Dockie (v1)

Джерело вимог: `docs/superpowers/specs/2026-12-27-dockie-browser-design.md`.

## Задачі

1. **Каркас застосунку.** `Cargo.toml` у корені (пакет `dockie`, бібліотека чистої логіки + бінарник),
   ті самі версії залежностей, що в `probe/`, щоб reuse-ити зібране в `target/`.
2. **Чиста логіка з тестами** (`src/lib.rs`): `tabs`, `address_input` (адреса/пошук + підказки),
   `history`, `bookmarks`, `prefs`, `cookies` (записи для JSON). Тести `cargo test --release --lib`.
3. **Вікно й рушій**: `app.rs` (winit, `Servo::spin_event_loop`, гарячі клавіші, ввід),
   `window.rs` (створення вікна, `WindowRenderingContext`, offscreen-контекст, egui_glow),
   `servo_engine.rs` (створення сторінок, делегат, cookies, діалоги/`<select>`).
4. **Інтерфейс** (`ui/`): адресний рядок із підказками (до 8, ↓/↑/Enter), смуга вкладок знизу,
   діалоги alert/confirm/prompt, список `<select>`.
5. **Початкова сторінка** (`start_page.rs`): HTML із пошуком і закладками, `data:` URL.
6. **Збірка**: `cargo build --release` з кореня; виправити помилки компіляції.
7. **Запуск і перевірка**: запустити `target/release/dockie.exe`, перевірити лог, процес, вікно;
   прогнати ручні сценарії з розділу 9 (сторінка, назад/вперед, вкладки, закладки, історія,
   `<select>`, alert/confirm/prompt, window.open).
8. **Пам'ять**: виміряти суму пам'яті процесів на 5 сторінках, порівняти з Brave (якщо Brave є).
9. **Коміт і push** у `origin/main`.

## Поза обсягом v1
Аудіо/відео, WebGL, пошук по сторінці, завантаження, приватні вікна, відновлення сесії,
кілька вікон, синхронізація.

## Стан виконання (28.12.2026)

- [x] 1. Каркас: `Cargo.toml` (`dockie`, lib + bin), `Cargo.lock`.
- [x] 2. Чиста логіка: `src/{lib,address_input,bookmarks,cookies,history,prefs,tabs}.rs`;
      `cargo test --release --lib` — 36 тестів, усі проходять.
- [x] 3. Вікно й рушій: `src/app.rs`, `src/engine.rs` (черга подій делегата), `src/cookies_bridge.rs`,
      `src/keymap.rs`. `WindowRenderingContext` + `OffscreenRenderingContext` + `egui_glow` — в `app.rs`.
- [x] 4. Інтерфейс: `src/ui/mod.rs` (тулбар, підказки, смуга вкладок), `src/ui/dialogs.rs`
      (alert/confirm/prompt, `<select>` з optgroup, багаторядкові списки з прокруткою).
- [x] 5. Стартова сторінка: `src/start_page.rs` (`data:` URL, пошук, закладки).
- [x] 6. Збірка: `cargo build --release` без попереджень; `target/release/dockie.exe`.
- [x] 7. Перевірено вручну в живому вікні:
      стартова сторінка; адресний рядок (адреса, пошук, підказки, стрілки/Enter); `Ctrl+L`;
      кнопки ← → ↻, `F5`, `Ctrl+R`, `Alt+←/→`; вкладки (`Ctrl+T/W`, `Ctrl+Tab`, `Ctrl+1..9`,
      хрестик, «+», перехід по `target=_blank` → нова вкладка, `window.open`);
      прокрутка колесом; ввід у полях сторінки; закладки (`Ctrl+D`, ☆/★, `bookmarks.json`);
      історія; `alert`/`confirm`/`prompt` (кнопки, Enter, Esc, клік по фону = скасування);
      `<select>` (звичайний і з optgroup); cookies (збереження у `cookies.json`, відновлення після
      перезапуску — сервер бачить cookie у запиті); закриття вікна → чистий вихід і збереження стану.
- [x] 8. Пам'ять (private / working set, сума по процесах): стартова сторінка 317/184 МБ;
      5 сторінок, multiprocess 735/781 МБ; 5 сторінок, один процес 659/539 МБ; Brave (окремий профіль,
      ті самі 5 сторінок) 496/828 МБ. За робочим набором Dockie не гірший, за приватними байтами —
      гірший; зафіксовано в README як відоме обмеження.
- [x] 9. Коміт і push у `origin/main`.

## Рішення та знахідки під час виконання

- **Один `RefCell` не потрібен**: делегат лише складає події в `EventQueue`, а `Running` обробляє їх
  після `Servo::spin_event_loop()` — без реентерабельних позичень стану.
- **Перемальовування**: `egui_ctx.set_request_repaint_callback` + `ControlFlow::WaitUntil` замість
  `has_requested_repaint()` (той повертає true і для відкладеного перемальовування — давало цикл
  300+ кадрів/с). `repaint: true` від `egui_winit` на `RedrawRequested` ігнорується.
- **Баг Servo 0.9.0 зі `<select>`** (servo/servo#50649): рушій одразу ховає список після показу,
  якщо клік сфокусував елемент. Обхід: ігноруємо `hide` для щойно відкритого списку; вибір пишемо
  у сторінку через `evaluate_javascript` (див. `apply_select_choice`).
- **Список `<select>`**: власна `Area` (не `Popup`), закриття по Esc/кліку поза списком після
  відпускання кнопки миші, що відкрила список; для довгих списків (>10 рядків) — `ScrollArea`.
- **Вікно**: `Window` знищується останнім (поля `Running` впорядковані), `Drop` робить GL-контекст
  активним і викликає `gui.destroy()`.
- **Cookies**: `site_data(StorageType::Cookies)` → `cookies_for_url("https://{site}/")` при
  `LoadStatus::Complete` і на виході; відновлення на старті. Cookie піддоменів можуть не зберігатися.
- **Кілька адрес у командному рядку** відкриваються кожна у своїй вкладці (використано і для
  вимірювання пам'яті).
- **Легкість**: `session_history_max_length = 5`, `js_mem_max = 256 МБ`,
  `thread_pool_webrender_workers_max = 2` (на вимірі 5 сторінок майже не позначилося).
- **Не зроблено**: файлові діалоги, color picker, контекстне меню сторінки, IME, tooltip сторінки —
  контролі рушія просто відкидаються (рушій вважає їх закритими).
