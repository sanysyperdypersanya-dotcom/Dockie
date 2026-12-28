//! The browser application: window, event routing, tabs, history, bookmarks
//! and persistence. Engine callbacks are queued in `engine.rs` and handled in
//! `pump()`, after `Servo::spin_event_loop()` has returned.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use egui_glow::EguiGlow;
use euclid::{Point2D, Scale, Size2D};
use servo::{
    DevicePoint, EventLoopWaker, InputEvent, LoadStatus, MouseButton as ServoMouseButton,
    MouseButtonAction, MouseButtonEvent, MouseLeftViewportEvent, MouseMoveEvent,
    OffscreenRenderingContext, Opts, Preferences, RenderingContext, Servo, ServoBuilder,
    UserContentManager, UserScript, WebView, WebViewBuilder, WebViewId, WheelDelta, WheelEvent,
    WheelMode, WindowRenderingContext,
};
use dockie::adblock;
use dockie::address_input;
use dockie::bookmarks::Bookmarks;
use dockie::command::Command as PaletteCommand;
use dockie::history::{self, History, HISTORY_FILE};
use dockie::prefs::{normalize_search_template, Prefs};
use dockie::session::{SessionContainer, SessionState, SessionTab};
use dockie::tabs::TabList;
use url::Url;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{
    ElementState, KeyEvent, MouseButton as WinitMouseButton, MouseScrollDelta, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::keyboard::{
    Key as WinitKey, KeyCode, ModifiersState, NamedKey as WinitNamedKey, PhysicalKey,
};
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use winit::window::{Window, WindowId};

use crate::compat;
use crate::cookies_bridge;
use crate::engine::{BlockerShared, Delegate, EngineEvent, EventQueue};
use crate::keymap;
use crate::start_page;
use crate::ui::dialogs::{self, DialogEntry, DialogKind};
use crate::ui::pages::{self, InternalPage, PagesState};
use crate::ui::{self, InputMode, UiAction, UiState};

/// Events sent to the winit event loop from other threads.
pub enum UserEvent {
    /// Servo asked to be spun (a page produced a frame, finished loading, ...).
    Wake,
}

/// Wakes the winit event loop from Servo's threads.
struct Waker {
    proxy: Mutex<EventLoopProxy<UserEvent>>,
}

impl Waker {
    fn new(proxy: EventLoopProxy<UserEvent>) -> Self {
        Self {
            proxy: Mutex::new(proxy),
        }
    }
}

impl EventLoopWaker for Waker {
    fn clone_box(&self) -> Box<dyn EventLoopWaker> {
        let proxy = self
            .proxy
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        Box::new(Waker::new(proxy))
    }

    fn wake(&self) {
        let proxy = self
            .proxy
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let _ = proxy.send_event(UserEvent::Wake);
    }
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

/// Opens a local file in the system's default program without spawning a
/// console process (the old `cmd /C start` flashed a `cmd.exe` window).
#[cfg(target_os = "windows")]
fn open_in_default_app(path: &Path) -> std::io::Result<()> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            window: *mut core::ffi::c_void,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show: i32,
        ) -> *mut core::ffi::c_void;
    }
    fn wide(text: &OsStr) -> Vec<u16> {
        text.encode_wide().chain(std::iter::once(0)).collect()
    }
    let operation = wide(OsStr::new("open"));
    let file = wide(path.as_os_str());
    // SW_SHOWNORMAL = 1; ShellExecuteW returns a value greater than 32 on success.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            operation.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        )
    };
    if result as isize > 32 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(target_os = "macos")]
fn open_in_default_app(path: &Path) -> std::io::Result<()> {
    std::process::Command::new("open")
        .arg(path)
        .spawn()
        .map(|_| ())
}

#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
fn open_in_default_app(path: &Path) -> std::io::Result<()> {
    std::process::Command::new("xdg-open")
        .arg(path)
        .spawn()
        .map(|_| ())
}

/// Where all local "volumes" live: `prefs.json`, `history.json`,
/// `bookmarks.json`, `cookies.json` and `session.json`. Every OS gets its
/// standard per-user data directory; `DOCKIE_DATA_DIR` overrides it (handy
/// for tests and portable setups). Nothing here is ever sent anywhere.
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("DOCKIE_DATA_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
    }
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    if cfg!(target_os = "windows") {
        // %APPDATA%\Dockie
        if let Some(appdata) = std::env::var_os("APPDATA") {
            if !appdata.is_empty() {
                return PathBuf::from(appdata).join("Dockie");
            }
        }
    } else if cfg!(target_os = "macos") {
        // ~/Library/Application Support/Dockie
        if let Some(home) = &home {
            return home
                .join("Library")
                .join("Application Support")
                .join("Dockie");
        }
    } else {
        // $XDG_DATA_HOME/dockie or ~/.local/share/dockie
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
            if !xdg.is_empty() {
                return PathBuf::from(xdg).join("dockie");
            }
        }
        if let Some(home) = &home {
            return home.join(".local").join("share").join("dockie");
        }
    }
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(".dockie")
}

/// UI font: egui's defaults plus Segoe UI (and Segoe UI Symbol for ★ ☆ ↻ ← →)
/// and Consolas for the monospace terminal UI, when they exist on this
/// Windows installation. Everything is loaded from local disk.
fn configure_fonts() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    for (path, name) in [
        (r"C:\Windows\Fonts\segoeui.ttf", "Segoe UI"),
        (r"C:\Windows\Fonts\seguisym.ttf", "Segoe UI Symbol"),
    ] {
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        fonts
            .font_data
            .insert(name.to_string(), Arc::new(egui::FontData::from_owned(bytes)));
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            if let Some(list) = fonts.families.get_mut(&family) {
                list.push(name.to_string());
            }
        }
    }
    // Consolas has Cyrillic and gives the command palette its terminal look.
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\consola.ttf") {
        fonts
            .font_data
            .insert("Consolas".to_string(), Arc::new(egui::FontData::from_owned(bytes)));
        if let Some(list) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
            list.insert(list.len().min(1), "Consolas".to_string());
        }
    }
    fonts
}

fn page_physical_size(inner: PhysicalSize<u32>, pixels_per_point: f32) -> PhysicalSize<u32> {
    let chrome_points = ui::TOOLBAR_HEIGHT;
    let chrome_px = (chrome_points * pixels_per_point).round() as u32;
    PhysicalSize::new(
        inner.width.max(1),
        inner.height.saturating_sub(chrome_px).max(1),
    )
}

/// A drag must not survive losing the pointer (cursor leaves the window or
/// the window loses focus): the mouse-up that ends the drag will never reach
/// us, and the next click would otherwise commit a stale drop.
fn window_event_cancels_drag(event: &WindowEvent) -> bool {
    matches!(
        event,
        WindowEvent::CursorLeft { .. } | WindowEvent::Focused(false)
    )
}

fn reapply_collapsed_containers(tabs: &mut TabList, states: &[(u64, bool)]) {
    for (container_id, collapsed) in states {
        tabs.set_container_collapsed(*container_id, *collapsed);
    }
}

fn page_keyboard_enabled(
    input_mode: InputMode,
    has_dialog: bool,
    palette_open: bool,
    paused: bool,
    renaming_container: bool,
) -> bool {
    input_mode == InputMode::Page
        && !has_dialog
        && !palette_open
        && !paused
        && !renaming_container
}

/// Entry point for the `ApplicationHandler`: owns the browser once the event
/// loop has started.
pub struct App {
    running: Option<Running>,
    data_dir: PathBuf,
    prefs: Prefs,
    initial_urls: Vec<String>,
    proxy: EventLoopProxy<UserEvent>,
    started: bool,
}

impl App {
    pub fn new(proxy: EventLoopProxy<UserEvent>, initial_urls: Vec<String>) -> Self {
        let data_dir = data_dir();
        let prefs = Prefs::load_from(&data_dir.join("prefs.json"));
        Self {
            running: None,
            data_dir,
            prefs,
            initial_urls,
            proxy,
            started: false,
        }
    }

    fn report_fatal(&self, error: &str) {
        eprintln!("dockie: {error}");
        let _ = std::fs::create_dir_all(&self.data_dir);
        let _ = std::fs::write(self.data_dir.join("last-error.txt"), error);
    }

    /// Sleeps until the next event, or until egui wants its next frame
    /// (blinking text cursor, animations), whichever comes first.
    fn wait_for_next_event(running: &Running, event_loop: &ActiveEventLoop, exit: bool) {
        if exit {
            event_loop.exit();
            return;
        }
        match running.next_wake() {
            Some(deadline) => event_loop.set_control_flow(ControlFlow::WaitUntil(deadline)),
            None => event_loop.set_control_flow(ControlFlow::Wait),
        }
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.started {
            return;
        }
        self.started = true;
        let prefs = std::mem::take(&mut self.prefs);
        let initial_urls = std::mem::take(&mut self.initial_urls);
        match Running::new(
            event_loop,
            self.proxy.clone(),
            self.data_dir.clone(),
            prefs,
            initial_urls,
        ) {
            Ok(mut running) => {
                let exit = running.pump();
                Self::wait_for_next_event(&running, event_loop, exit);
                self.running = Some(running);
            },
            Err(error) => {
                self.report_fatal(&error);
                event_loop.exit();
            },
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        let Some(running) = self.running.as_mut() else {
            return;
        };
        let mut exit = running.on_window_event(&event);
        if !exit {
            exit = running.pump();
        }
        Self::wait_for_next_event(running, event_loop, exit);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, _event: UserEvent) {
        let Some(running) = self.running.as_mut() else {
            return;
        };
        let exit = running.pump();
        Self::wait_for_next_event(running, event_loop, exit);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let Some(running) = self.running.as_mut() else {
            return;
        };
        let exit = running.pump();
        Self::wait_for_next_event(running, event_loop, exit);
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(mut running) = self.running.take() {
            running.shutdown();
        }
    }
}

/// Everything that exists once the window is open. Field order matters for
/// dropping: `window` must be dropped after the GL contexts and egui.
struct Running {
    servo: Servo,
    /// User scripts shared by every WebView (site compatibility shims).
    user_content: Rc<UserContentManager>,
    /// Ad-block rules and counters shared with the engine delegate.
    blocker: Rc<RefCell<BlockerShared>>,
    delegate: Rc<Delegate>,
    events: EventQueue,
    gui: EguiGlow,
    offscreen: Rc<OffscreenRenderingContext>,
    prefs: Prefs,
    data_dir: PathBuf,
    history: History,
    bookmarks: Bookmarks,
    tabs: TabList,
    /// Web views keyed by the id of their tab in `tabs`.
    webviews: HashMap<u64, WebView>,
    /// Containers put on pause (like `docker pause`): they stay visible in the
    /// dock with an amber dot, ignore input and are never focused until resumed.
    paused_tabs: HashSet<u64>,
    /// Tabs whose page must be painted again before the next blit.
    dirty_pages: HashSet<u64>,
    dialogs: Vec<DialogEntry>,
    ui: UiState,
    /// State of the built-in local pages (history search, settings draft).
    pages: PagesState,
    modifiers: ModifiersState,
    cursor_physical: Option<PhysicalPosition<f64>>,
    cursor_over_page: bool,
    /// When egui asked for its next frame (cursor blink, animations). Written
    /// by egui's repaint callback, read when the event loop goes to sleep.
    repaint_at: Arc<Mutex<Option<Instant>>>,
    needs_redraw: bool,
    exit_requested: bool,
    frame: u64,
    window_title: String,
    window: Window,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.offscreen.make_current();
        self.gui.destroy();
    }
}

impl Running {
    fn new(
        event_loop: &ActiveEventLoop,
        proxy: EventLoopProxy<UserEvent>,
        data_dir: PathBuf,
        prefs: Prefs,
        initial_urls: Vec<String>,
    ) -> Result<Self, String> {
        let attributes = Window::default_attributes()
            .with_title("Dockie")
            .with_inner_size(LogicalSize::new(1280.0, 820.0))
            .with_min_inner_size(LogicalSize::new(520.0, 360.0));
        let window = event_loop
            .create_window(attributes)
            .map_err(|error| format!("не вдалося створити вікно: {error}"))?;

        let display_handle = event_loop
            .display_handle()
            .map_err(|error| format!("немає display handle: {error}"))?;
        let window_handle = window
            .window_handle()
            .map_err(|error| format!("немає window handle: {error}"))?;
        let inner_size = window.inner_size();
        let window_context = Rc::new(
            WindowRenderingContext::new(display_handle, window_handle, inner_size)
                .map_err(|error| format!("не вдалося створити OpenGL-контекст вікна: {error:?}"))?,
        );
        window_context
            .make_current()
            .map_err(|error| format!("не вдалося зробити OpenGL-контекст активним: {error:?}"))?;

        let pixels_per_point = window.scale_factor() as f32;
        let offscreen = Rc::new(
            window_context.offscreen_context(page_physical_size(inner_size, pixels_per_point)),
        );

        let gui = EguiGlow::new(event_loop, offscreen.glow_gl_api(), None, None, false);
        gui.egui_ctx.set_fonts(configure_fonts());
        gui.egui_ctx.options_mut(|options| {
            options.zoom_with_keyboard = false;
        });
        // Dark Docker-inspired palette for all browser chrome.
        ui::theme::apply(&gui.egui_ctx);

        // egui tells us when it wants to be drawn again (next frame for an
        // animation, or a later moment for a blinking text cursor). Only the
        // earliest of those moments is kept; the event loop sleeps until then.
        let repaint_at: Arc<Mutex<Option<Instant>>> = Arc::new(Mutex::new(None));
        {
            let repaint_at = repaint_at.clone();
            gui.egui_ctx.set_request_repaint_callback(move |info| {
                let when = Instant::now() + info.delay;
                let mut slot = repaint_at
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                *slot = Some(match *slot {
                    Some(existing) => existing.min(when),
                    None => when,
                });
            });
        }

        let mut opts = Opts::default();
        opts.multiprocess = prefs.multiprocess;
        let mut preferences = Preferences::default();
        // Keep the back/forward history (and the pages kept alive for it) short,
        // put a ceiling on JavaScript heaps and use fewer WebRender workers:
        // the browser is meant to stay light.
        preferences.session_history_max_length = 5;
        preferences.js_mem_max = 256 * 1024 * 1024;
        preferences.thread_pool_webrender_workers_max = 2;
        let servo = ServoBuilder::default()
            .opts(opts)
            .preferences(preferences)
            .event_loop_waker(Box::new(Waker::new(proxy)))
            .build();
        servo.setup_logging();
        log::info!("Dockie starting, data dir: {}", data_dir.display());

        let user_content = Rc::new(UserContentManager::new(&servo));
        user_content.add_script(Rc::new(UserScript::from(
            compat::GOOGLE_CONTAINER_QUERY_SCRIPT,
        )));

        let blocker = Rc::new(RefCell::new(BlockerShared::new(
            &data_dir,
            prefs.adblock_enabled,
        )));
        let events = EventQueue::default();
        let delegate = Delegate::new(events.clone(), blocker.clone());

        let now = unix_now();
        cookies_bridge::restore(&servo, &data_dir, now);
        let history = History::load_from(&data_dir.join(HISTORY_FILE));
        let bookmarks = Bookmarks::load_from(&data_dir.join("bookmarks.json"));
        let pages = PagesState::new(&prefs);

        let mut running = Running {
            servo,
            user_content,
            blocker,
            delegate,
            events,
            gui,
            offscreen,
            prefs,
            data_dir,
            history,
            bookmarks,
            tabs: TabList::new(),
            webviews: HashMap::new(),
            paused_tabs: HashSet::new(),
            dirty_pages: HashSet::new(),
            dialogs: Vec::new(),
            ui: UiState::default(),
            pages,
            modifiers: ModifiersState::empty(),
            cursor_physical: None,
            cursor_over_page: false,
            repaint_at,
            needs_redraw: false,
            exit_requested: false,
            frame: 0,
            window_title: String::new(),
            window,
        };

        // Each address given on the command line opens in its own tab. With
        // no addresses the previous session (session.json) is restored unless
        // the "open start page on launch" setting is selected; otherwise the
        // browser starts with the start page.
        if initial_urls.is_empty() {
            if !running.prefs.restore_session || !running.restore_session() {
                running.open_new_tab();
            }
        } else {
            let mut opened_any = false;
            for input in initial_urls {
                let resolved = address_input::resolve(&input, &running.prefs.search_url);
                match Url::parse(&resolved) {
                    Ok(url) => {
                        running.open_tab(url, "Завантаження…");
                        opened_any = true;
                    },
                    Err(error) => log::warn!("cannot open {input:?}: {error}"),
                }
            }
            if !opened_any {
                running.open_new_tab();
            }
        }

        running.window.request_redraw();
        Ok(running)
    }

    // ------------------------------------------------------------------
    // Engine events
    // ------------------------------------------------------------------

    /// Spins Servo, processes the queued callbacks and asks for a redraw if
    /// anything visible changed. Returns true when the browser should exit.
    fn pump(&mut self) -> bool {
        if self.exit_requested {
            return true;
        }
        for _ in 0..16 {
            self.servo.spin_event_loop();
            let events = self.events.take();
            if events.is_empty() {
                break;
            }
            for event in events {
                self.handle_engine_event(event);
                if self.exit_requested {
                    break;
                }
            }
            if self.exit_requested {
                break;
            }
        }
        if self.exit_requested {
            return true;
        }
        if self.take_due_repaint() {
            self.needs_redraw = true;
        }
        if self.needs_redraw {
            self.needs_redraw = false;
            self.window.request_redraw();
        }
        false
    }

    /// True once the moment egui asked to be redrawn at has come.
    fn take_due_repaint(&self) -> bool {
        let mut slot = self
            .repaint_at
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match *slot {
            Some(when) if when <= Instant::now() => {
                *slot = None;
                true
            },
            _ => false,
        }
    }

    /// When the event loop should wake up for egui's next frame, if one is
    /// scheduled for later.
    fn next_wake(&self) -> Option<Instant> {
        *self
            .repaint_at
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn tab_for_webview(&self, id: WebViewId) -> Option<u64> {
        self.webviews
            .iter()
            .find(|(_, webview)| webview.id() == id)
            .map(|(tab_id, _)| *tab_id)
    }

    fn handle_engine_event(&mut self, event: EngineEvent) {
        match event {
            EngineEvent::NewFrame(id) => {
                if let Some(tab_id) = self.tab_for_webview(id) {
                    // A paused container is frozen: new frames are not painted
                    // until it is resumed or activated again.
                    if self.tabs.active_id() == Some(tab_id)
                        && !self.paused_tabs.contains(&tab_id)
                    {
                        self.dirty_pages.insert(tab_id);
                        self.needs_redraw = true;
                    }
                }
            },
            EngineEvent::BlockedChanged(id) => {
                if self.tab_for_webview(id) == self.tabs.active_id() {
                    self.needs_redraw = true;
                }
            },
            EngineEvent::UrlChanged(id, url) => {
                let Some(tab_id) = self.tab_for_webview(id) else {
                    return;
                };
                let text = url.as_str().to_string();
                let shown = if start_page::is_start_url(&text) || text == "about:blank" {
                    String::new()
                } else {
                    text
                };
                self.tabs.set_url(tab_id, shown);
                if self.tabs.active_id() == Some(tab_id) {
                    self.update_window_title();
                    self.needs_redraw = true;
                }
                self.save_session();
            },
            EngineEvent::OpenDataDir => {
                log::debug!("start page asked to open the local data folder");
                self.open_data_dir();
            },
            EngineEvent::TitleChanged(id, title) => {
                let Some(tab_id) = self.tab_for_webview(id) else {
                    return;
                };
                let title = title.unwrap_or_default();
                self.tabs.set_title(tab_id, &title);
                if self.tabs.active_id() == Some(tab_id) {
                    let url = self.tab_url(tab_id);
                    if self.prefs.save_history
                        && history::is_web_url(&url)
                        && self.history.update_title(&url, &title)
                    {
                        self.save_history();
                    }
                    self.update_window_title();
                    self.needs_redraw = true;
                }
            },
            EngineEvent::LoadStatusChanged(id, status) => {
                if !matches!(status, LoadStatus::Complete | LoadStatus::Stopped) {
                    return;
                }
                let Some(tab_id) = self.tab_for_webview(id) else {
                    return;
                };
                self.record_history_for(tab_id);
                cookies_bridge::save(&self.servo, &self.data_dir, unix_now());
            },
            EngineEvent::Closed(id) => {
                if let Some(tab_id) = self.tab_for_webview(id) {
                    self.close_tab(tab_id);
                }
            },
            EngineEvent::Crashed(id, reason) => {
                log::error!("page crashed: {reason}");
                if let Some(tab_id) = self.tab_for_webview(id) {
                    self.tabs.set_title(tab_id, "Збій");
                    if self.tabs.active_id() == Some(tab_id) {
                        self.update_window_title();
                        self.needs_redraw = true;
                    }
                }
            },
            EngineEvent::CreateNew(_parent, request) => {
                log::debug!("page asked for a new window (window.open / target=_blank)");
                let pixels_per_point = self.window.scale_factor() as f32;
                let webview = request
                    .builder(self.offscreen.clone())
                    .hidpi_scale_factor(Scale::new(pixels_per_point))
                    .delegate(self.delegate.clone())
                    .user_content_manager(self.user_content.clone())
                    .build();
                let tab_id = self.tabs.open("Нова вкладка", "");
                self.webviews.insert(tab_id, webview);
                self.dirty_pages.insert(tab_id);
                self.activate_tab(tab_id);
            },
            EngineEvent::ShowControl(id, control) => {
                let Some(tab_id) = self.tab_for_webview(id) else {
                    return;
                };
                // Controls this browser does not present (file pickers, colour
                // pickers, tooltips, context menus, IME) are simply dropped,
                // which makes the engine treat them as dismissed.
                let Some(entry) = dialogs::entry_from_control(tab_id, self.frame, control) else {
                    return;
                };
                // Only one dialog per tab: a new one replaces the old one.
                self.dialogs.retain(|dialog| dialog.tab_id != tab_id);
                self.dialogs.push(entry);
                if self.tabs.active_id() == Some(tab_id) {
                    self.needs_redraw = true;
                }
            },
            EngineEvent::HideControl(id, control_id) => {
                let Some(tab_id) = self.tab_for_webview(id) else {
                    return;
                };
                // Workaround for Servo 0.9.0 (servo/servo#50649): clicking an
                // unfocused <select> shows its list and then focuses the
                // element; the resulting focus event makes the engine hide
                // the control before the list was even drawn once. Keep the
                // list on screen; when the user answers, `apply_select_choice`
                // writes the choice into the page because the engine has
                // already forgotten the control.
                let buggy_hide = self.dialogs.iter().any(|dialog| {
                    dialog.tab_id == tab_id
                        && dialog.control_id == control_id
                        && !dialog.shown
                        && matches!(dialog.kind, DialogKind::Select { .. })
                });
                if buggy_hide {
                    log::debug!("keeping the freshly opened <select> list (engine hid it on focus)");
                    return;
                }
                let before = self.dialogs.len();
                self.dialogs
                    .retain(|dialog| !(dialog.tab_id == tab_id && dialog.control_id == control_id));
                if self.dialogs.len() != before && self.tabs.active_id() == Some(tab_id) {
                    self.needs_redraw = true;
                }
            },
        }
    }

    // ------------------------------------------------------------------
    // Tab and page management
    // ------------------------------------------------------------------

    fn tab_url(&self, tab_id: u64) -> String {
        self.tabs
            .get(tab_id)
            .map(|tab| tab.url.clone())
            .unwrap_or_default()
    }

    fn active_webview(&self) -> Option<&WebView> {
        self.tabs
            .active_id()
            .and_then(|tab_id| self.webviews.get(&tab_id))
    }

    fn has_active_dialog(&self) -> bool {
        let active = self.tabs.active_id();
        self.dialogs
            .iter()
            .any(|dialog| Some(dialog.tab_id) == active)
    }

    /// True when the page under the pointer must ignore mouse and keyboard
    /// input: the address suggestions popup, the command palette, a dialog, a
    /// paused container or an open egui menu (the dock's context menu).
    fn page_input_blocked(&self) -> bool {
        self.ui.suggestions_open
            || self.ui.palette.open
            || self.ui.renaming_container.is_some()
            || self.has_active_dialog()
            || self.active_is_paused()
            || self.active_internal_page().is_some()
            || egui::Popup::is_any_open(&self.gui.egui_ctx)
    }

    /// The built-in page (`dockie://history` / `dockie://settings`) a tab shows.
    fn tab_internal_page(&self, tab_id: u64) -> Option<InternalPage> {
        self.tabs
            .get(tab_id)
            .and_then(|tab| pages::internal_page(&tab.url))
    }

    fn active_internal_page(&self) -> Option<InternalPage> {
        self.tabs.active_id().and_then(|id| self.tab_internal_page(id))
    }

    /// Opens a new tab with a built-in local page (no WebView).
    fn open_internal_tab(&mut self, page: InternalPage) -> Option<u64> {
        let url = Url::parse(page.url()).ok()?;
        self.open_tab_at(usize::MAX, url, page.title())
    }

    /// True when the active container is on pause (`docker pause`).
    fn active_is_paused(&self) -> bool {
        self.tabs
            .active_id()
            .is_some_and(|id| self.paused_tabs.contains(&id))
    }

    /// Dashboard counters for the start page. `extra` is the number of
    /// containers about to be added (one when a new start-page tab is created).
    fn start_status(&self, extra: usize) -> start_page::StartStatus {
        let paused = self.paused_tabs.len();
        let total = self.tabs.len() + extra;
        start_page::StartStatus {
            running: total.saturating_sub(paused),
            paused,
        }
    }

    /// Short, privacy-friendly label for the data folder shown on the start
    /// page (`%APPDATA%\Dockie` instead of the full path with the user name).
    /// Custom locations outside the user's profile are shown as they are.
    fn data_dir_label(&self) -> String {
        if cfg!(target_os = "windows") {
            if let Some(appdata) = std::env::var_os("APPDATA") {
                if let Ok(rest) = self.data_dir.strip_prefix(PathBuf::from(appdata)) {
                    return format!("%APPDATA%\\{}", rest.display());
                }
            }
        } else if let Some(home) = std::env::var_os("HOME") {
            if let Ok(rest) = self.data_dir.strip_prefix(PathBuf::from(home)) {
                return format!("~/{}", rest.display());
            }
        }
        self.data_dir.display().to_string()
    }

    /// Shows the webview of the active tab and hides all others. A paused
    /// active container stays on screen (frozen) but is never focused.
    fn sync_visibility(&mut self) {
        let active = self.tabs.active_id();
        let page_has_focus = self.ui.input_mode == InputMode::Page && !self.active_is_paused();
        for (tab_id, webview) in &self.webviews {
            if Some(*tab_id) == active {
                webview.show();
                webview.set_focused(page_has_focus);
            } else {
                webview.hide();
                webview.set_focused(false);
            }
        }
    }

    fn spawn_webview(&self, url: Url) -> WebView {
        let pixels_per_point = self.window.scale_factor() as f32;
        WebViewBuilder::new(&self.servo, self.offscreen.clone())
            .url(url)
            .hidpi_scale_factor(Scale::new(pixels_per_point))
            .delegate(self.delegate.clone())
            .user_content_manager(self.user_content.clone())
            .build()
    }

    /// Adds a tab (WebView or internal page) at `index` without activating it.
    fn create_tab_at(&mut self, index: usize, url: Url, title: &str) -> Option<u64> {
        if let Some(page) = pages::internal_page(url.as_str()) {
            return Some(self.tabs.open_at(index, page.title(), page.url()));
        }
        // The internal start page has no address of its own; ordinary URLs are
        // known right away (so the address bar, session and duplicate work
        // even before the engine reports UrlChanged).
        let shown = if start_page::is_start_url(url.as_str()) || url.as_str() == "about:blank" {
            String::new()
        } else {
            url.as_str().to_string()
        };
        let webview = self.spawn_webview(url);
        let tab_id = self.tabs.open_at(index, title, shown);
        self.webviews.insert(tab_id, webview);
        self.dirty_pages.insert(tab_id);
        Some(tab_id)
    }

    fn open_tab_at(&mut self, index: usize, url: Url, title: &str) -> Option<u64> {
        let is_internal = pages::internal_page(url.as_str()).is_some();
        let tab_id = self.create_tab_at(index, url, title)?;
        if is_internal {
            self.pages.reset_view(&self.prefs);
        }
        self.activate_tab(tab_id);
        Some(tab_id)
    }

    fn start_page_url(&self, extra: usize) -> Option<Url> {
        let status = self.start_status(extra);
        let start = start_page::start_url(
            self.bookmarks.items(),
            &status,
            &self.data_dir_label(),
            &self.prefs.search_url,
        );
        match Url::parse(&start) {
            Ok(url) => Some(url),
            Err(error) => {
                log::error!("start page URL is invalid: {error}");
                None
            },
        }
    }

    /// Spawns a new tab with the local start page at the end of the strip.
    fn open_new_tab(&mut self) -> Option<u64> {
        self.open_new_tab_at(usize::MAX)
    }

    fn open_new_tab_at(&mut self, index: usize) -> Option<u64> {
        let url = self.start_page_url(1)?;
        self.open_tab_at(index, url, "Нова вкладка")
    }

    fn create_start_tab_at(&mut self, index: usize) -> Option<u64> {
        let url = self.start_page_url(1)?;
        self.create_tab_at(index, url, "Нова вкладка")
    }

    fn open_tab(&mut self, url: Url, title: &str) -> Option<u64> {
        self.open_tab_at(usize::MAX, url, title)
    }

    /// Makes `tab_id` the active tab and brings the whole UI in sync with it.
    /// Activating a paused container resumes it (like clicking a paused
    /// container to bring it back).
    fn activate_tab(&mut self, tab_id: u64) {
        if !self.tabs.activate_id(tab_id) {
            return;
        }
        self.paused_tabs.remove(&tab_id);
        self.ui.input_mode = InputMode::Page;
        self.ui.address_dirty = false;
        self.ui.focus_address = false;
        self.ui.suggestions.clear();
        self.ui.suggestion_index = None;
        self.ui.suggestions_open = false;
        self.ui.palette.open = false;
        self.ui.palette.error = None;
        let url = self.tab_url(tab_id);
        self.ui.address_text = url.clone();
        self.ui.synced_url = url;
        self.cursor_over_page = false;
        self.gui.egui_ctx.memory_mut(|memory| memory.stop_text_input());
        self.sync_visibility();
        self.dirty_pages.insert(tab_id);
        self.update_window_title();
        self.refresh_start_pages();
        self.save_session();
        self.window.request_redraw();
    }

    fn close_active_tab(&mut self) {
        if let Some(tab_id) = self.tabs.active_id() {
            self.close_tab(tab_id);
        }
    }

    fn close_tab(&mut self, tab_id: u64) {
        if self.tabs.close_id(tab_id).is_none() {
            return;
        }
        let removed = self.webviews.remove(&tab_id);
        self.dirty_pages.remove(&tab_id);
        self.paused_tabs.remove(&tab_id);
        self.dialogs.retain(|dialog| dialog.tab_id != tab_id);
        match self.tabs.active_id() {
            Some(_) => self.after_active_tab_changed(),
            None => {
                self.save_session();
                self.exit_requested = true;
            },
        }
        drop(removed);
    }

    fn after_active_tab_changed(&mut self) {
        let Some(active) = self.tabs.active_id() else {
            self.save_session();
            return;
        };
        self.ui.input_mode = InputMode::Page;
        self.ui.address_dirty = false;
        self.ui.focus_address = false;
        self.ui.suggestions.clear();
        self.ui.suggestion_index = None;
        self.ui.suggestions_open = false;
        self.ui.palette.open = false;
        self.ui.palette.error = None;
        let url = self.tab_url(active);
        self.ui.address_text = url.clone();
        self.ui.synced_url = url;
        self.cursor_over_page = false;
        self.gui.egui_ctx.memory_mut(|memory| memory.stop_text_input());
        self.sync_visibility();
        self.dirty_pages.insert(active);
        self.update_window_title();
        self.refresh_start_pages();
        self.save_session();
        self.window.request_redraw();
    }

    // ------------------------------------------------------------------
    // Container folders (the Ship sidebar tree)
    // ------------------------------------------------------------------

    fn new_container(&mut self) {
        let name = self.tabs.next_container_name();
        self.tabs.create_container(name);
        self.save_session();
        self.window.request_redraw();
    }

    fn toggle_container(&mut self, container_id: u64) {
        if self.tabs.toggle_container(container_id).is_some() {
            self.save_session();
            self.window.request_redraw();
        }
    }

    fn rename_container(&mut self, container_id: u64, name: String) {
        self.tabs.rename_container(container_id, name);
        self.ui.renaming_container = None;
        self.save_session();
        self.window.request_redraw();
    }

    fn move_open_tab(&mut self, tab_id: u64, index: usize) {
        if self.tabs.move_open_tab(tab_id, index) {
            self.save_session();
            self.window.request_redraw();
        }
    }

    fn move_container(&mut self, container_id: u64, index: usize) {
        if self.tabs.move_container(container_id, index) {
            self.save_session();
            self.window.request_redraw();
        }
    }

    fn move_stored_tab_to(&mut self, tab_id: u64, container_id: u64, index: usize) {
        if self.tabs.move_stored_tab(tab_id, container_id, index) {
            self.save_session();
            self.window.request_redraw();
        }
    }

    fn delete_stored_tab(&mut self, tab_id: u64) {
        if self.tabs.delete_stored(tab_id) {
            self.save_session();
            self.window.request_redraw();
        }
    }

    /// Moves an open tab into a container shelf; its WebView is dropped and
    /// pause is cleared. If it was the last open tab, a fresh start tab opens.
    fn store_open_tab(&mut self, tab_id: u64, container_id: u64, index: usize) {
        if !self.tabs.store_tab(tab_id, container_id, index) {
            return;
        }
        let removed = self.webviews.remove(&tab_id);
        self.dirty_pages.remove(&tab_id);
        self.paused_tabs.remove(&tab_id);
        self.dialogs.retain(|dialog| dialog.tab_id != tab_id);
        if self.tabs.active_id().is_some() {
            self.after_active_tab_changed();
        } else {
            self.open_new_tab();
        }
        drop(removed);
    }

    fn save_active_tab_to(&mut self, container_id: u64) {
        if let Some(active) = self.tabs.active_id() {
            self.store_open_tab(active, container_id, usize::MAX);
        }
    }

    /// Opens a stored tab in the top strip, keeping its id. Its page is
    /// created only now (start, internal or a fresh WebView).
    fn open_stored_tab(&mut self, stored_id: u64, open_index: usize) {
        let Some(stored) = self.tabs.stored_tab(stored_id).cloned() else {
            return;
        };
        if !self.tabs.open_stored(stored_id, open_index) {
            return;
        }
        let mut reset_pages = false;
        if stored.url.is_empty() {
            self.tabs.set_title(stored_id, "Нова вкладка");
            self.tabs.set_url(stored_id, "");
            if let Some(url) = self.start_page_url(0) {
                let webview = self.spawn_webview(url);
                self.webviews.insert(stored_id, webview);
                self.dirty_pages.insert(stored_id);
            }
        } else if let Some(page) = pages::internal_page(&stored.url) {
            self.tabs.set_title(stored_id, page.title());
            self.tabs.set_url(stored_id, page.url());
            reset_pages = true;
        } else {
            match Url::parse(&stored.url) {
                Ok(url) => {
                    let shown = if start_page::is_start_url(url.as_str())
                        || url.as_str() == "about:blank"
                    {
                        String::new()
                    } else {
                        stored.url.clone()
                    };
                    self.tabs.set_url(stored_id, shown);
                    let webview = self.spawn_webview(url);
                    self.webviews.insert(stored_id, webview);
                    self.dirty_pages.insert(stored_id);
                },
                Err(error) => {
                    log::warn!("cannot open stored tab {:?}: {error}", stored.url);
                    self.tabs.set_url(stored_id, stored.url.clone());
                },
            }
        }
        if reset_pages {
            self.pages.reset_view(&self.prefs);
        }
        self.activate_tab(stored_id);
    }

    fn delete_container(&mut self, container_id: u64) {
        if self.tabs.remove_container(container_id).is_none() {
            return;
        }
        self.save_session();
        self.window.request_redraw();
    }

    // ------------------------------------------------------------------
    // Container lifecycle (pause / resume / restart / duplicate)
    // ------------------------------------------------------------------

    /// Next container after `tab_id` (wrapping around) that is still running.
    /// Returns None when every other container is paused.
    fn next_running_tab_after(&self, tab_id: u64) -> Option<u64> {
        let tabs = self.tabs.tabs();
        let count = tabs.len();
        if count <= 1 {
            return None;
        }
        let start = tabs.iter().position(|tab| tab.id == tab_id).unwrap_or(0);
        for step in 1..count {
            let candidate = &tabs[(start + step) % count];
            if !self.paused_tabs.contains(&candidate.id) {
                return Some(candidate.id);
            }
        }
        None
    }

    /// `docker pause`: the container stops taking input, focus and repainting.
    /// If it was the active tab, the next running container becomes active;
    /// when no other container is running it stays on screen frozen (amber
    /// dot). Paused containers are never resumed behind the user's back.
    fn pause_tab(&mut self, tab_id: u64) {
        if self.tabs.get(tab_id).is_none() || !self.paused_tabs.insert(tab_id) {
            return;
        }
        if self.tabs.active_id() == Some(tab_id) {
            self.leave_page_cursor();
            match self.next_running_tab_after(tab_id) {
                Some(next_id) => self.activate_tab(next_id),
                None => {
                    if let Some(webview) = self.webviews.get(&tab_id) {
                        webview.set_focused(false);
                    }
                },
            }
        }
        self.sync_visibility();
        self.refresh_start_pages();
        self.save_session();
        self.window.request_redraw();
    }

    /// `docker unpause`: the container is running again; if it is the active
    /// tab it gets keyboard focus back.
    fn resume_tab(&mut self, tab_id: u64) {
        if !self.paused_tabs.remove(&tab_id) {
            return;
        }
        self.sync_visibility();
        self.dirty_pages.insert(tab_id);
        self.refresh_start_pages();
        self.save_session();
        self.window.request_redraw();
    }

    /// `docker restart`: hard reload that drops the HTTP cache first.
    fn hard_reload_active(&mut self) {
        let Some(tab_id) = self.tabs.active_id() else {
            return;
        };
        self.paused_tabs.remove(&tab_id);
        self.ui.address_dirty = false;
        self.servo.network_manager().clear_cache();
        self.sync_visibility();
        if self.tab_internal_page(tab_id).is_some() {
            // Rebuild the built-in page from the current prefs/history.
            self.pages.reset_view(&self.prefs);
        } else if self.tab_is_start_page(tab_id) {
            if let (Some(url), Some(webview)) =
                (self.fresh_start_url(), self.webviews.get(&tab_id))
            {
                webview.load(url);
            }
        } else if let Some(webview) = self.webviews.get(&tab_id) {
            webview.reload();
        }
        self.refresh_start_pages();
        self.save_session();
        self.window.request_redraw();
    }

    fn restart_tab(&mut self, tab_id: u64) {
        if self.tabs.get(tab_id).is_none() {
            return;
        }
        if self.tabs.active_id() != Some(tab_id) {
            self.activate_tab(tab_id);
        }
        self.enter_page_mode();
        self.hard_reload_active();
    }

    fn duplicate_tab(&mut self, tab_id: u64) {
        let Some(tab) = self.tabs.get(tab_id) else {
            return;
        };
        let url = tab.url.clone();
        if url.is_empty() {
            // The start page has no URL of its own: duplicate it as a new tab.
            self.open_new_tab();
            return;
        }
        if let Some(page) = pages::internal_page(&url) {
            self.open_internal_tab(page);
            return;
        }
        let title = if tab.title.is_empty() {
            "Завантаження…".to_string()
        } else {
            tab.title.clone()
        };
        match Url::parse(&url) {
            Ok(parsed) => {
                self.open_tab(parsed, &title);
            },
            Err(error) => {
                log::warn!("cannot duplicate {url:?}: {error}");
                self.open_new_tab();
            },
        }
    }

    /// Opens the local data directory ("volumes") in the OS file manager.
    fn open_data_dir(&mut self) {
        let dir = self.data_dir.clone();
        if let Err(error) = std::fs::create_dir_all(&dir) {
            log::warn!("could not create data directory: {error}");
            return;
        }
        let spawned = if cfg!(target_os = "windows") {
            std::process::Command::new("explorer.exe").arg(&dir).spawn()
        } else if cfg!(target_os = "macos") {
            std::process::Command::new("open").arg(&dir).spawn()
        } else {
            std::process::Command::new("xdg-open").arg(&dir).spawn()
        };
        match spawned {
            Ok(_) => log::info!("opened data directory {}", dir.display()),
            Err(error) => log::warn!("could not open data directory: {error}"),
        }
    }

    // ------------------------------------------------------------------
    // Session (open containers) persistence
    // ------------------------------------------------------------------

    fn save_session(&self) {
        let containers = self
            .tabs
            .containers()
            .iter()
            .map(|container| SessionContainer {
                name: container.name.clone(),
                collapsed: container.collapsed,
                tabs: container
                    .tabs
                    .iter()
                    .map(|tab| SessionTab {
                        url: tab.url.clone(),
                        paused: false,
                        title: tab.title.clone(),
                    })
                    .collect(),
            })
            .collect();
        let open = self
            .tabs
            .tabs()
            .iter()
            .map(|tab| SessionTab {
                url: tab.url.clone(),
                paused: self.paused_tabs.contains(&tab.id),
                title: String::new(),
            })
            .collect();
        let session = SessionState {
            containers,
            tabs: Vec::new(),
            open,
            active: self.tabs.active_index().unwrap_or(0),
        };
        if let Err(error) = session.save_to(&self.data_dir.join("session.json")) {
            log::warn!("could not save session: {error}");
        }
    }

    /// Restores container shelves and open tabs of the previous run. Returns
    /// false when there are no open tabs to restore (first start or shelves
    /// only); the caller then opens a fresh start tab.
    fn restore_session(&mut self) -> bool {
        let session = SessionState::load_from(&self.data_dir.join("session.json"));
        if session.is_empty() {
            return false;
        }
        let mut collapsed_states: Vec<(u64, bool)> = Vec::new();
        for saved_container in &session.containers {
            // Older builds auto-named folders "Загальна"/"Нова папка":
            // migrate those to the numbered defaults, keep custom names.
            let name = if matches!(saved_container.name.as_str(), "Загальна" | "Нова папка") {
                self.tabs.next_container_name()
            } else {
                saved_container.name.clone()
            };
            let container_id = self.tabs.create_container(name);
            if saved_container.collapsed {
                self.tabs.set_container_collapsed(container_id, true);
            }
            for item in &saved_container.tabs {
                self.tabs.add_stored(
                    container_id,
                    item.title.clone(),
                    item.url.clone(),
                );
            }
            collapsed_states.push((container_id, saved_container.collapsed));
        }

        let mut opened: Vec<(u64, bool)> = Vec::new();
        for item in &session.open {
            let tab_id = if item.url.is_empty() {
                self.create_start_tab_at(usize::MAX)
            } else if pages::internal_page(&item.url).is_some() {
                Url::parse(&item.url)
                    .ok()
                    .and_then(|url| self.create_tab_at(usize::MAX, url, ""))
            } else {
                match Url::parse(&item.url) {
                    Ok(url) => self.create_tab_at(usize::MAX, url, "Завантаження…"),
                    Err(error) => {
                        log::warn!("skipping saved address {:?}: {error}", item.url);
                        None
                    },
                }
            };
            if let Some(id) = tab_id {
                if item.paused {
                    self.paused_tabs.insert(id);
                }
                opened.push((id, item.paused));
            }
        }
        if opened.is_empty() {
            return false;
        }
        let index = session.active.min(opened.len() - 1);
        let (active_id, was_paused) = opened[index];
        self.activate_tab(active_id);
        reapply_collapsed_containers(&mut self.tabs, &collapsed_states);
        if was_paused {
            // The active container was paused when the session was saved.
            self.paused_tabs.insert(active_id);
            self.sync_visibility();
        }
        self.refresh_start_pages();
        self.save_session();
        true
    }

    /// Pushes fresh container counters and the saved "Образи" list into every
    /// open start page so the dashboards stay live while tabs are opened,
    /// paused, closed or bookmarked.
    fn refresh_start_pages(&self) {
        let status = self.start_status(0);
        let running_label = start_page::containers_label(status.running);
        let paused_text = start_page::paused_label(status.paused);
        let images_html = start_page::images_section_html(self.bookmarks.items());
        let template_js = start_page::search_template_js(&self.prefs.search_url);
        let running_js = serde_json::to_string(&running_label).unwrap_or_default();
        let paused_js = serde_json::to_string(&paused_text).unwrap_or_default();
        let images_js = serde_json::to_string(&images_html).unwrap_or_default();
        let display = if status.paused > 0 { "'inline-flex'" } else { "'none'" };
        let script = format!(
            "(function(){{window.__dockieSearchTemplate={template_js};\
             var c=document.getElementById('c-count');if(c){{c.textContent={running_js};}}\
             var p=document.getElementById('c-paused');if(p){{p.textContent={paused_js};}}\
             var w=document.getElementById('c-paused-wrap');if(w){{w.style.display={display};}}\
             var s=document.getElementById('c-images');if(s){{s.innerHTML={images_js};}}}})()"
        );
        for (tab_id, webview) in &self.webviews {
            // Paused start pages stay frozen; `resume_tab` refreshes them.
            if self.paused_tabs.contains(tab_id) {
                continue;
            }
            if self.tab_is_start_page(*tab_id) {
                webview.evaluate_javascript(script.clone(), |_result| {});
            }
        }
    }

    /// True for the built-in dashboard tabs (they have no address of their own).
    fn tab_is_start_page(&self, tab_id: u64) -> bool {
        self.tabs.get(tab_id).is_some_and(|tab| tab.url.is_empty())
    }

    /// A freshly built start page URL for the current tabs and saved images.
    fn fresh_start_url(&self) -> Option<Url> {
        let status = self.start_status(0);
        let start = start_page::start_url(
            self.bookmarks.items(),
            &status,
            &self.data_dir_label(),
            &self.prefs.search_url,
        );
        match Url::parse(&start) {
            Ok(url) => Some(url),
            Err(error) => {
                log::error!("start page URL is invalid: {error}");
                None
            },
        }
    }

    // ------------------------------------------------------------------
    // Command palette (Ctrl+K)
    // ------------------------------------------------------------------

    fn open_palette(&mut self) {
        if self.has_active_dialog() || self.tabs.is_empty() {
            return;
        }
        self.ui.palette.open = true;
        self.ui.palette.input.clear();
        self.ui.palette.error = None;
        self.ui.palette.focus_requested = true;
        self.ui.input_mode = InputMode::Page;
        self.ui.address_dirty = false;
        self.ui.revert_address = true;
        self.ui.focus_address = false;
        self.ui.suggestions.clear();
        self.ui.suggestion_index = None;
        self.ui.suggestions_open = false;
        self.gui.egui_ctx.memory_mut(|memory| memory.stop_text_input());
        if let Some(webview) = self.active_webview() {
            webview.set_focused(false);
        }
        self.leave_page_cursor();
        self.window.request_redraw();
    }

    fn close_palette(&mut self) {
        self.ui.palette.open = false;
        self.ui.palette.error = None;
        self.ui.palette.input.clear();
        self.gui.egui_ctx.memory_mut(|memory| memory.stop_text_input());
        self.enter_page_mode();
        self.window.request_redraw();
    }

    fn run_palette_command(&mut self, command: PaletteCommand) {
        self.ui.palette.open = false;
        self.ui.palette.error = None;
        self.ui.palette.input.clear();
        self.gui.egui_ctx.memory_mut(|memory| memory.stop_text_input());
        match command {
            PaletteCommand::Run(query) => {
                let resolved = address_input::resolve(&query, &self.prefs.search_url);
                match Url::parse(&resolved) {
                    Ok(url) => {
                        self.open_tab(url, "Завантаження…");
                    },
                    Err(error) => log::warn!("cannot open {query:?}: {error}"),
                }
            },
            PaletteCommand::Restart => {
                self.enter_page_mode();
                self.hard_reload_active();
            },
            PaletteCommand::Remove => self.close_active_tab(),
            PaletteCommand::New => {
                self.open_new_tab();
            },
            PaletteCommand::Volume => {
                self.open_data_dir();
                self.enter_page_mode();
            },
            PaletteCommand::History => {
                self.open_internal_tab(InternalPage::History);
            },
            PaletteCommand::Settings => {
                self.open_internal_tab(InternalPage::Settings);
            },
            PaletteCommand::Pause => {
                if let Some(tab_id) = self.tabs.active_id() {
                    self.pause_tab(tab_id);
                }
            },
            PaletteCommand::Resume => {
                if let Some(tab_id) = self.tabs.active_id() {
                    self.resume_tab(tab_id);
                }
            },
        }
        self.window.request_redraw();
    }

    fn next_tab(&mut self) {
        if let Some(tab_id) = self.tabs.next() {
            self.activate_tab(tab_id);
        }
    }

    fn prev_tab(&mut self) {
        if let Some(tab_id) = self.tabs.prev() {
            self.activate_tab(tab_id);
        }
    }

    fn select_tab_number(&mut self, number: usize) {
        if let Some(tab_id) = self.tabs.select_shortcut(number) {
            self.activate_tab(tab_id);
        }
    }

    fn update_window_title(&mut self) {
        let title = match self.tabs.active() {
            Some(tab) if !tab.title.is_empty() => tab.title.clone(),
            Some(tab) if !tab.url.is_empty() => tab.url.clone(),
            _ => "Нова вкладка".to_string(),
        };
        let full = format!("{title} — Dockie");
        if full != self.window_title {
            self.window.set_title(&full);
            self.window_title = full;
        }
    }

    fn save_prefs(&self) {
        if let Err(error) = self.prefs.save_to(&self.data_dir.join("prefs.json")) {
            log::warn!("could not save prefs: {error}");
        }
    }

    fn save_history(&self) {
        if let Err(error) = self.history.save_to(&self.data_dir.join(HISTORY_FILE)) {
            log::warn!("could not save history: {error}");
        }
    }

    fn record_history_for(&mut self, tab_id: u64) {
        if !self.prefs.save_history {
            return;
        }
        let Some(webview) = self.webviews.get(&tab_id) else {
            return;
        };
        let Some(url) = webview.url() else {
            return;
        };
        let url = url.as_str().to_string();
        if !history::is_web_url(&url) {
            return;
        }
        let title = webview.page_title().unwrap_or_default();
        let now = unix_now() as u64;
        if self.history.record(&url, &title, now) {
            self.save_history();
        }
    }

    /// Called on exit: stores every local volume (cookies, prefs, history,
    /// bookmarks, session) into the user's data directory.
    fn shutdown(&mut self) {
        let now = unix_now();
        cookies_bridge::save(&self.servo, &self.data_dir, now);
        let prefs_path = self.data_dir.join("prefs.json");
        if let Err(error) = self.prefs.save_to(&prefs_path) {
            log::warn!("could not save prefs: {error}");
        }
        if let Err(error) = self.history.save_to(&self.data_dir.join(HISTORY_FILE)) {
            log::warn!("could not save history: {error}");
        }
        if let Err(error) = self.bookmarks.save_to(&self.data_dir.join("bookmarks.json")) {
            log::warn!("could not save bookmarks: {error}");
        }
        self.save_session();
        log::info!("Dockie shut down cleanly");
    }

    // ------------------------------------------------------------------
    // Address bar and navigation
    // ------------------------------------------------------------------

    fn enter_page_mode(&mut self) {
        self.ui.input_mode = InputMode::Page;
        self.ui.address_dirty = false;
        self.ui.suggestions.clear();
        self.ui.suggestion_index = None;
        self.ui.suggestions_open = false;
        // Internal pages use egui text fields of their own: leaving the address
        // bar by clicking one of them must not steal the keyboard focus back.
        if self.active_internal_page().is_none() {
            self.gui.egui_ctx.memory_mut(|memory| memory.stop_text_input());
        }
        let focused = !self.active_is_paused();
        if let Some(webview) = self.active_webview() {
            webview.set_focused(focused);
        }
    }

    /// Keeps the address bar in sync with the active tab unless the user is
    /// typing in it.
    fn sync_address(&mut self) {
        let tab_url = self.tabs.active().map(|tab| tab.url.clone()).unwrap_or_default();
        if self.ui.revert_address {
            self.ui.revert_address = false;
            self.ui.address_text = tab_url.clone();
            self.ui.synced_url = tab_url;
        } else if !self.ui.address_dirty && self.ui.synced_url != tab_url {
            self.ui.address_text = tab_url.clone();
            self.ui.synced_url = tab_url;
        }
    }

    fn focus_address_bar(&mut self) {
        let tab_url = self.tabs.active().map(|tab| tab.url.clone()).unwrap_or_default();
        self.ui.palette.open = false;
        self.ui.palette.error = None;
        self.ui.input_mode = InputMode::Address;
        self.ui.address_dirty = true;
        self.ui.address_text = tab_url.clone();
        self.ui.synced_url = tab_url;
        self.ui.focus_address = true;
        self.ui.suggestions = address_input::suggestions(
            &self.ui.address_text,
            self.bookmarks.items(),
            self.history.entries(),
            8,
        );
        self.ui.suggestion_index = None;
        if let Some(webview) = self.active_webview() {
            webview.set_focused(false);
        }
        self.window.request_redraw();
    }

    /// Resumes the active container when it was paused: an explicit
    /// navigation or reload brings a paused container back to running.
    fn resume_active_if_paused(&mut self) -> bool {
        let Some(tab_id) = self.tabs.active_id() else {
            return false;
        };
        if !self.paused_tabs.remove(&tab_id) {
            return false;
        }
        self.dirty_pages.insert(tab_id);
        self.sync_visibility();
        self.refresh_start_pages();
        self.save_session();
        true
    }

    fn navigate_active(&mut self, url_str: &str) {
        let Some(tab_id) = self.tabs.active_id() else {
            return;
        };
        let trimmed = url_str.trim();
        let lower = trimmed.to_ascii_lowercase();
        self.resume_active_if_paused();
        self.ui.address_dirty = false;
        self.ui.suggestions.clear();
        self.ui.suggestion_index = None;
        self.ui.suggestions_open = false;
        self.ui.input_mode = InputMode::Page;
        self.gui.egui_ctx.memory_mut(|memory| memory.stop_text_input());

        if let Some(page) = pages::internal_page(&lower) {
            // Turn the current tab into a built-in page: its WebView is no
            // longer needed.
            let removed = self.webviews.remove(&tab_id);
            self.dirty_pages.remove(&tab_id);
            self.dialogs.retain(|dialog| dialog.tab_id != tab_id);
            self.tabs.set_title(tab_id, page.title());
            self.tabs.set_url(tab_id, page.url());
            self.pages.reset_view(&self.prefs);
            self.ui.address_text = page.url().to_string();
            self.ui.synced_url = page.url().to_string();
            self.sync_visibility();
            self.update_window_title();
            self.refresh_start_pages();
            self.save_session();
            self.window.request_redraw();
            drop(removed);
            return;
        }

        let Ok(url) = Url::parse(trimmed) else {
            log::warn!("cannot open {url_str:?}: not a valid URL");
            return;
        };
        if self.webviews.contains_key(&tab_id) {
            self.ui.address_text = url.to_string();
            self.ui.synced_url = url.to_string();
            if let Some(webview) = self.webviews.get(&tab_id) {
                webview.set_focused(true);
                webview.load(url);
            }
            return;
        }
        // Leaving a built-in internal page: create the WebView in this same tab.
        let pixels_per_point = self.window.scale_factor() as f32;
        let shown = if start_page::is_start_url(url.as_str()) || url.as_str() == "about:blank" {
            String::new()
        } else {
            url.as_str().to_string()
        };
        let webview = WebViewBuilder::new(&self.servo, self.offscreen.clone())
            .url(url)
            .hidpi_scale_factor(Scale::new(pixels_per_point))
            .delegate(self.delegate.clone())
            .user_content_manager(self.user_content.clone())
            .build();
        self.webviews.insert(tab_id, webview);
        self.tabs.set_title(tab_id, "Завантаження…");
        self.tabs.set_url(tab_id, shown.clone());
        self.ui.address_text = shown.clone();
        self.ui.synced_url = shown;
        self.dirty_pages.insert(tab_id);
        self.sync_visibility();
        self.update_window_title();
        self.refresh_start_pages();
        self.save_session();
        self.window.request_redraw();
    }

    fn reload_active(&mut self) {
        self.resume_active_if_paused();
        self.ui.address_dirty = false;
        let Some(tab_id) = self.tabs.active_id() else {
            return;
        };
        if self.tab_internal_page(tab_id).is_some() {
            self.pages.reset_view(&self.prefs);
            self.window.request_redraw();
            return;
        }
        if self.tab_is_start_page(tab_id) {
            // Reloading the built-in dashboard rebuilds it from the current
            // saved images and container counters.
            if let (Some(url), Some(webview)) =
                (self.fresh_start_url(), self.webviews.get(&tab_id))
            {
                webview.load(url);
            }
            return;
        }
        if let Some(webview) = self.webviews.get(&tab_id) {
            webview.reload();
        }
    }

    fn go_back(&mut self) {
        if !self.active_webview().is_some_and(|webview| webview.can_go_back()) {
            return;
        }
        self.resume_active_if_paused();
        self.ui.address_dirty = false;
        if let Some(webview) = self.active_webview() {
            webview.go_back(1);
        }
    }

    fn go_forward(&mut self) {
        if !self
            .active_webview()
            .is_some_and(|webview| webview.can_go_forward())
        {
            return;
        }
        self.resume_active_if_paused();
        self.ui.address_dirty = false;
        if let Some(webview) = self.active_webview() {
            webview.go_forward(1);
        }
    }

    fn toggle_bookmark(&mut self) {
        let Some(tab) = self.tabs.active() else {
            return;
        };
        if tab.url.is_empty() || pages::internal_page(&tab.url).is_some() {
            return;
        }
        let url = tab.url.clone();
        let title = if tab.title.is_empty() {
            url.clone()
        } else {
            tab.title.clone()
        };
        self.bookmarks.toggle(&url, &title, unix_now() as u64);
        if let Err(error) = self.bookmarks.save_to(&self.data_dir.join("bookmarks.json")) {
            log::warn!("could not save bookmarks: {error}");
        }
        // Keep the "Образи" list of already open dashboards in sync.
        self.refresh_start_pages();
        self.window.request_redraw();
    }

    fn set_search_url(&mut self, url: String) {
        let Some(template) = normalize_search_template(&url) else {
            return;
        };
        self.prefs.search_url = template.clone();
        self.pages.sync_search(&template);
        self.save_prefs();
        self.refresh_start_pages();
        self.window.request_redraw();
    }

    /// Opens `history.txt` in the default text editor.
    fn open_history_file(&mut self) {
        self.save_history();
        let path = self.data_dir.join(HISTORY_FILE);
        match open_in_default_app(&path) {
            Ok(()) => log::info!("opened history file {}", path.display()),
            Err(error) => log::warn!("could not open history file {}: {error}", path.display()),
        }
    }

    fn set_adblock_enabled(&mut self, enabled: bool) {
        self.prefs.adblock_enabled = enabled;
        self.save_prefs();
        self.blocker.borrow_mut().set_enabled(enabled);
        self.window.request_redraw();
    }

    fn open_filters_file(&mut self) {
        match adblock::ensure_filters_file(&self.data_dir) {
            Ok(path) => match open_in_default_app(&path) {
                Ok(()) => log::info!("opened filters file {}", path.display()),
                Err(error) => {
                    log::warn!("could not open filters file {}: {error}", path.display())
                },
            },
            Err(error) => log::warn!("could not create filters file: {error}"),
        }
    }

    fn reload_filters(&mut self) {
        self.blocker.borrow_mut().reload(&self.data_dir);
        self.window.request_redraw();
    }

    fn handle_action(&mut self, action: UiAction) {
        match action {
            UiAction::Back => self.go_back(),
            UiAction::Forward => self.go_forward(),
            UiAction::Reload => self.reload_active(),
            UiAction::Navigate(url) => self.navigate_active(&url),
            UiAction::ActivateTab(tab_id) => self.activate_tab(tab_id),
            UiAction::CloseTab(tab_id) => self.close_tab(tab_id),
            UiAction::NewTab => {
                self.open_new_tab();
            },
            UiAction::ToggleSidebar => {
                self.prefs.sidebar_collapsed = !self.prefs.sidebar_collapsed;
                self.save_prefs();
                self.window.request_redraw();
            },
            UiAction::OpenInternal(page) => {
                self.open_internal_tab(page);
            },
            UiAction::OpenDataDir => self.open_data_dir(),
            UiAction::SetSearchUrl(url) => self.set_search_url(url),
            UiAction::SetRestoreSession(value) => {
                self.prefs.restore_session = value;
                self.save_prefs();
                self.window.request_redraw();
            },
            UiAction::SetSaveHistory(value) => {
                self.prefs.save_history = value;
                self.save_prefs();
                self.window.request_redraw();
            },
            UiAction::SetMultiprocess(value) => {
                self.prefs.multiprocess = value;
                self.save_prefs();
                self.window.request_redraw();
            },
            UiAction::SetAdblockEnabled(value) => self.set_adblock_enabled(value),
            UiAction::OpenFiltersFile => self.open_filters_file(),
            UiAction::ReloadFilters => self.reload_filters(),
            UiAction::ClearHistory => {
                self.history.clear();
                self.pages.confirm_clear_history = false;
                self.save_history();
                self.window.request_redraw();
            },
            UiAction::OpenHistoryFile => self.open_history_file(),
            UiAction::NewContainer => self.new_container(),
            UiAction::RenameContainer(container_id, name) => {
                self.rename_container(container_id, name);
            },
            UiAction::DeleteContainer(container_id) => self.delete_container(container_id),
            UiAction::ToggleContainer(container_id) => self.toggle_container(container_id),
            UiAction::OpenStored(tab_id, index) => self.open_stored_tab(tab_id, index),
            UiAction::DeleteStoredTab(tab_id) => self.delete_stored_tab(tab_id),
            UiAction::StoreTab(tab_id, container_id, index) => {
                self.store_open_tab(tab_id, container_id, index);
            },
            UiAction::SaveActiveTabTo(container_id) => self.save_active_tab_to(container_id),
            UiAction::MoveStoredTab(tab_id, container_id, index) => {
                self.move_stored_tab_to(tab_id, container_id, index);
            },
            UiAction::MoveOpenTab(tab_id, index) => self.move_open_tab(tab_id, index),
            UiAction::MoveContainer(container_id, index) => {
                self.move_container(container_id, index);
            },
            UiAction::ToggleBookmark => self.toggle_bookmark(),
            UiAction::FocusPage => self.enter_page_mode(),
            UiAction::PauseTab(tab_id) => self.pause_tab(tab_id),
            UiAction::ResumeTab(tab_id) => self.resume_tab(tab_id),
            UiAction::RestartTab(tab_id) => self.restart_tab(tab_id),
            UiAction::DuplicateTab(tab_id) => self.duplicate_tab(tab_id),
            UiAction::OpenPalette => self.open_palette(),
            UiAction::ClosePalette => self.close_palette(),
            UiAction::PaletteCommand(command) => self.run_palette_command(command),
        }
    }

    // ------------------------------------------------------------------
    // Rendering
    // ------------------------------------------------------------------

    fn redraw(&mut self) {
        let Some(active_tab) = self.tabs.active_id() else {
            return;
        };
        self.frame = self.frame.wrapping_add(1);
        let pixels_per_point = self.window.scale_factor() as f32;

        if let Err(error) = self.offscreen.make_current() {
            log::warn!("could not make the GL context current: {error:?}");
        }
        self.sync_address();

        let active_webview = self.webviews.get(&active_tab);
        let can_go_back = active_webview.is_some_and(|webview| webview.can_go_back());
        let can_go_forward = active_webview.is_some_and(|webview| webview.can_go_forward());
        let current_url = self.tabs.get(active_tab).map(|tab| tab.url.clone()).unwrap_or_default();
        let internal = pages::internal_page(&current_url);
        let can_bookmark = !current_url.is_empty() && internal.is_none();
        let bookmarked = can_bookmark && self.bookmarks.contains(&current_url);
        let shield = {
            let shared = self.blocker.borrow();
            let blocked_page = self
                .webviews
                .get(&active_tab)
                .map(|webview| shared.blocked_for(webview.id()))
                .unwrap_or(0);
            let site = if current_url.is_empty() {
                "Нова вкладка".to_string()
            } else {
                Url::parse(&current_url)
                    .ok()
                    .and_then(|url| url.host_str().map(|host| host.to_string()))
                    .unwrap_or_else(|| current_url.clone())
            };
            ui::ShieldUi {
                enabled: self.prefs.adblock_enabled,
                blocked_page,
                blocked_total: shared.blocked_total,
                rule_count: shared.rule_count,
                warning: shared.filters_warning.clone(),
                site,
            }
        };

        let mut actions: Vec<UiAction> = Vec::new();
        let mut select_choice: Option<Vec<usize>> = None;

        {
            let Running {
                gui,
                window,
                tabs,
                webviews,
                offscreen,
                ui,
                bookmarks,
                history,
                prefs,
                dialogs,
                dirty_pages,
                paused_tabs,
                pages: pages_state,
                data_dir,
                ..
            } = self;

            gui.run(window, |ui_root| {
                // Top tab strip, address toolbar, then the Ship sidebar.
                ui::tab_bar::show(
                    ui_root,
                    tabs,
                    Some(active_tab),
                    paused_tabs,
                    &mut ui.dock_drag,
                    !prefs.sidebar_collapsed,
                    &mut actions,
                );
                let suggestions_open = ui::toolbar(
                    ui_root,
                    ui,
                    prefs.sidebar_collapsed,
                    can_go_back,
                    can_go_forward,
                    bookmarked,
                    can_bookmark,
                    bookmarks,
                    history,
                    &prefs.search_url,
                    &shield,
                    &mut actions,
                );
                ui.suggestions_open = suggestions_open;
                if !prefs.sidebar_collapsed {
                    ui::show_sidebar(
                        ui_root,
                        tabs,
                        &mut ui.renaming_container,
                        &mut ui.dock_drag,
                        &mut actions,
                    );
                }

                // The rest of the window is the page.
                let page_rect = ui_root.available_rect_before_wrap();
                ui.page_rect = page_rect;
                let active_paused = paused_tabs.contains(&active_tab);
                egui::CentralPanel::no_frame().show_inside(ui_root, |ui| {
                    if let Some(page) = internal {
                        egui::Frame::new().fill(ui::theme::BG).show(ui, |ui| {
                            ui.set_min_size(ui.available_size());
                            if active_paused {
                                let title = tabs
                                    .get(active_tab)
                                    .map(|tab| tab.title.as_str())
                                    .unwrap_or_else(|| page.title());
                                pages::show_paused(ui, active_tab, title, &mut actions);
                            } else {
                                match page {
                                    InternalPage::History => pages::show_history(
                                        ui,
                                        history,
                                        prefs.save_history,
                                        pages_state,
                                        &mut actions,
                                    ),
                                    InternalPage::Settings => {
                                        let data_dir_text = data_dir.display().to_string();
                                        pages::show_settings(
                                            ui,
                                            prefs,
                                            &data_dir_text,
                                            history.len(),
                                            &shield,
                                            pages_state,
                                            &mut actions,
                                        );
                                    },
                                }
                            }
                        });
                    }
                });

                // Keep the active webview (and the shared offscreen
                // framebuffer) at the size of the page area.
                let mut resized = false;
                let width_points = page_rect.width().max(1.0);
                let height_points = page_rect.height().max(1.0);
                let physical = PhysicalSize::new(
                    (width_points * pixels_per_point).round().max(1.0) as u32,
                    (height_points * pixels_per_point).round().max(1.0) as u32,
                );
                let hidpi = Scale::<f32, servo::DeviceIndependentPixel, servo::DevicePixel>::new(
                    pixels_per_point,
                );
                if let Some(webview) = webviews.get(&active_tab) {
                    if webview.hidpi_scale_factor() != hidpi {
                        webview.set_hidpi_scale_factor(hidpi);
                    }
                    let size = webview.size();
                    if size.width.round() as u32 != physical.width
                        || size.height.round() as u32 != physical.height
                    {
                        webview.resize(physical);
                        resized = true;
                    }
                }
                if resized {
                    for tab in tabs.tabs() {
                        dirty_pages.insert(tab.id);
                    }
                }

                // Paint the page into the offscreen framebuffer if it changed.
                if let Some(webview) = webviews.get(&active_tab) {
                    if dirty_pages.remove(&active_tab) || resized {
                        webview.paint();
                    }
                }

                // alert/confirm/prompt and <select> of the active tab.
                if let Some(index) = dialogs.iter().position(|dialog| dialog.tab_id == active_tab) {
                    let entry = dialogs.swap_remove(index);
                    let shown = dialogs::show(ui_root.ctx(), entry, page_rect, pixels_per_point);
                    if let Some(entry) = shown.entry {
                        dialogs.push(entry);
                    }
                    if shown.select_choice.is_some() {
                        select_choice = shown.select_choice;
                    }
                }

                // Terminal-style command palette (Ctrl+K), on top of the page.
                ui::palette::command_palette(
                    ui_root.ctx(),
                    &mut ui.palette,
                    &prefs.search_url,
                    page_rect.top(),
                    &mut actions,
                );

                // Blit the painted page under the panels and dialogs. Built-in
                // internal pages are drawn by egui instead of the WebView.
                if internal.is_none() {
                    if let Some(render_to_parent) = offscreen.render_to_parent_callback() {
                        ui_root
                            .ctx()
                            .layer_painter(egui::LayerId::background())
                            .add(egui::PaintCallback {
                                rect: page_rect,
                                callback: Arc::new(egui_glow::CallbackFn::new(
                                    move |info, painter| {
                                        let clip = info.viewport_in_pixels();
                                        let rect_in_parent = euclid::Rect::new(
                                            Point2D::new(clip.left_px, clip.from_bottom_px),
                                            Size2D::new(clip.width_px, clip.height_px),
                                        );
                                        render_to_parent(painter.gl(), rect_in_parent);
                                    },
                                )),
                            });
                    }
                }
            });
        }

        if let Err(error) = self.offscreen.make_current() {
            log::warn!("could not make the GL context current: {error:?}");
        }
        self.offscreen.parent_context().prepare_for_rendering();
        self.gui.paint(&self.window);
        self.offscreen.parent_context().present();

        for action in actions {
            self.handle_action(action);
        }
        if let Some(choice) = select_choice {
            self.apply_select_choice(active_tab, &choice);
        }
    }

    /// Writes the option indices chosen in a `<select>` list into the focused
    /// select element, firing `input` and `change` when the value changed.
    /// Needed because Servo 0.9.0 can forget the embedder control right after
    /// showing it (see `EngineEvent::HideControl`).
    fn apply_select_choice(&mut self, tab_id: u64, choice: &[usize]) {
        let indices = choice
            .iter()
            .map(|index| index.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let script = format!(
            "(function(){{\
             var el=document.activeElement;\
             if(!el||el.tagName!=='SELECT'){{return 'no-select';}}\
             var wanted=[{indices}];var opts=el.options;var changed=false;\
             if(el.multiple){{\
               for(var i=0;i<opts.length;i++){{\
                 var want=wanted.indexOf(i)!==-1;\
                 if(opts[i].selected!==want){{opts[i].selected=want;changed=true;}}\
               }}\
             }}else{{\
               var first=wanted.length?wanted[0]:-1;\
               if(first>=0&&first<opts.length&&el.selectedIndex!==first){{el.selectedIndex=first;changed=true;}}\
             }}\
             if(changed){{\
               el.dispatchEvent(new Event('input',{{bubbles:true}}));\
               el.dispatchEvent(new Event('change',{{bubbles:true}}));\
             }}\
             return changed?'changed':'same';}})()"
        );
        if let Some(webview) = self.webviews.get(&tab_id) {
            webview.evaluate_javascript(script, |_result| {});
        }
    }

    // ------------------------------------------------------------------
    // Window events and input routing
    // ------------------------------------------------------------------

    /// Handles one winit event. Returns true when the browser should exit.
    fn on_window_event(&mut self, event: &WindowEvent) -> bool {
        if window_event_cancels_drag(event) {
            self.ui.dock_drag.item = None;
        }
        // Browser shortcuts and modifier state come before egui.
        match event {
            WindowEvent::ModifiersChanged(modifiers) => self.modifiers = modifiers.state(),
            WindowEvent::KeyboardInput {
                event: key_event,
                is_synthetic,
                ..
            } => {
                if key_event.state == ElementState::Pressed
                    && !*is_synthetic
                    && self.handle_shortcut(key_event)
                {
                    self.window.request_redraw();
                    return false;
                }
            },
            _ => {},
        }

        // egui sees every event so hover, clicks, typing and IME keep working.
        let response = self.gui.on_window_event(&self.window, event);
        // egui-winit reports `repaint: true` for `RedrawRequested` itself; asking
        // for another redraw here would spin the event loop at full speed.
        if response.repaint && !matches!(event, WindowEvent::RedrawRequested) {
            self.window.request_redraw();
        }

        match event {
            WindowEvent::CloseRequested => return true,
            WindowEvent::RedrawRequested => self.redraw(),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                for tab in self.tabs.tabs() {
                    self.dirty_pages.insert(tab.id);
                }
                self.window.request_redraw();
            },
            WindowEvent::CursorMoved { position, .. } => self.on_cursor_moved(*position),
            WindowEvent::CursorLeft { .. } => {
                self.cursor_physical = None;
                self.leave_page_cursor();
            },
            WindowEvent::MouseInput { state, button, .. } => self.on_mouse_input(*state, *button),
            WindowEvent::MouseWheel { delta, .. } => self.on_mouse_wheel(*delta),
            WindowEvent::KeyboardInput {
                event: key_event,
                is_synthetic,
                ..
            } => {
                if !(*is_synthetic && key_event.state == ElementState::Pressed) {
                    self.on_keyboard_input(key_event);
                }
            },
            WindowEvent::Focused(false) => self.leave_page_cursor(),
            WindowEvent::ThemeChanged(theme) => {
                let theme = match theme {
                    winit::window::Theme::Light => servo::Theme::Light,
                    winit::window::Theme::Dark => servo::Theme::Dark,
                };
                for webview in self.webviews.values() {
                    webview.notify_theme_change(theme);
                }
            },
            _ => {},
        }
        false
    }

    fn handle_shortcut(&mut self, event: &KeyEvent) -> bool {
        let modifiers = self.modifiers;
        let ctrl = modifiers.control_key();
        let shift = modifiers.shift_key();
        let alt = modifiers.alt_key();

        // While the command palette is open it owns the keyboard; only
        // Ctrl+K closes it again (Esc and Enter are handled by the palette).
        if self.ui.palette.open {
            if ctrl && !alt && matches!(event.physical_key, PhysicalKey::Code(KeyCode::KeyK)) {
                self.close_palette();
                return true;
            }
            return false;
        }

        // Inline folder rename owns the keyboard (Enter/Esc/typing go to the
        // egui text field, not to shortcuts or the page).
        if self.ui.renaming_container.is_some() {
            return false;
        }

        if !ctrl && !alt && matches!(&event.logical_key, WinitKey::Named(WinitNamedKey::F5)) {
            self.reload_active();
            return true;
        }
        if alt && !ctrl {
            match &event.logical_key {
                WinitKey::Named(WinitNamedKey::ArrowLeft) => {
                    self.go_back();
                    return true;
                },
                WinitKey::Named(WinitNamedKey::ArrowRight) => {
                    self.go_forward();
                    return true;
                },
                _ => {},
            }
        }
        if !ctrl {
            return false;
        }
        let PhysicalKey::Code(code) = event.physical_key else {
            return false;
        };
        match code {
            KeyCode::KeyK if !shift && !alt => {
                self.open_palette();
                true
            },
            KeyCode::KeyH if !shift && !alt => {
                self.open_internal_tab(InternalPage::History);
                true
            },
            KeyCode::Comma if !shift && !alt => {
                self.open_internal_tab(InternalPage::Settings);
                true
            },
            KeyCode::KeyT if !shift && !alt => {
                self.open_new_tab();
                true
            },
            KeyCode::KeyW if !shift && !alt => {
                self.close_active_tab();
                true
            },
            KeyCode::KeyL if !shift && !alt => {
                self.focus_address_bar();
                true
            },
            KeyCode::KeyD if !shift && !alt => {
                self.toggle_bookmark();
                true
            },
            KeyCode::KeyR if !shift && !alt => {
                self.reload_active();
                true
            },
            KeyCode::Tab if !alt => {
                if shift {
                    self.prev_tab();
                } else {
                    self.next_tab();
                }
                true
            },
            KeyCode::Digit1 if !alt => {
                self.select_tab_number(1);
                true
            },
            KeyCode::Digit2 if !alt => {
                self.select_tab_number(2);
                true
            },
            KeyCode::Digit3 if !alt => {
                self.select_tab_number(3);
                true
            },
            KeyCode::Digit4 if !alt => {
                self.select_tab_number(4);
                true
            },
            KeyCode::Digit5 if !alt => {
                self.select_tab_number(5);
                true
            },
            KeyCode::Digit6 if !alt => {
                self.select_tab_number(6);
                true
            },
            KeyCode::Digit7 if !alt => {
                self.select_tab_number(7);
                true
            },
            KeyCode::Digit8 if !alt => {
                self.select_tab_number(8);
                true
            },
            KeyCode::Digit9 if !alt => {
                self.select_tab_number(9);
                true
            },
            _ => false,
        }
    }

    fn cursor_in_page_rect(&self, position: PhysicalPosition<f64>) -> bool {
        let rect = self.ui.page_rect;
        if rect.width() <= 0.0 || rect.height() <= 0.0 {
            return false;
        }
        let scale = self.window.scale_factor();
        let x = (position.x / scale) as f32;
        let y = (position.y / scale) as f32;
        rect.contains(egui::pos2(x, y))
    }

    /// Pointer position relative to the top-left corner of the page, in
    /// physical pixels, as Servo expects it.
    fn page_point(&self, position: PhysicalPosition<f64>) -> Option<servo::WebViewPoint> {
        let rect = self.ui.page_rect;
        if rect.width() <= 0.0 || rect.height() <= 0.0 {
            return None;
        }
        let scale = self.window.scale_factor();
        let x = (position.x - rect.min.x as f64 * scale) as f32;
        let y = (position.y - rect.min.y as f64 * scale) as f32;
        Some(DevicePoint::new(x, y).into())
    }

    fn leave_page_cursor(&mut self) {
        if self.cursor_over_page {
            if let Some(webview) = self.active_webview() {
                webview.notify_input_event(InputEvent::MouseLeftViewport(
                    MouseLeftViewportEvent::default(),
                ));
            }
            self.cursor_over_page = false;
        }
    }

    fn on_cursor_moved(&mut self, position: PhysicalPosition<f64>) {
        self.cursor_physical = Some(position);
        let over_page = self.cursor_in_page_rect(position);
        let forward = over_page
            && self.ui.input_mode == InputMode::Page
            && !self.page_input_blocked();
        if forward {
            if let (Some(webview), Some(point)) =
                (self.active_webview(), self.page_point(position))
            {
                webview.notify_input_event(InputEvent::MouseMove(MouseMoveEvent::new(point)));
                self.cursor_over_page = true;
            }
        } else if self.cursor_over_page {
            self.leave_page_cursor();
        }
    }

    fn on_mouse_input(&mut self, state: ElementState, button: WinitMouseButton) {
        let Some(position) = self.cursor_physical else {
            return;
        };
        if !self.cursor_in_page_rect(position) || self.page_input_blocked() {
            return;
        }
        let servo_button = match button {
            WinitMouseButton::Left => ServoMouseButton::Primary,
            WinitMouseButton::Right => ServoMouseButton::Secondary,
            WinitMouseButton::Middle => ServoMouseButton::Auxiliary,
            WinitMouseButton::Back => ServoMouseButton::Back,
            WinitMouseButton::Forward => ServoMouseButton::Forward,
            WinitMouseButton::Other(value) => ServoMouseButton::Other(value),
        };
        if self.ui.input_mode != InputMode::Page {
            // A click on the page leaves the address bar behind.
            let starts_click = state == ElementState::Pressed
                && matches!(button, WinitMouseButton::Left | WinitMouseButton::Right);
            if starts_click {
                self.enter_page_mode();
            } else {
                return;
            }
        }
        let action = match state {
            ElementState::Pressed => MouseButtonAction::Down,
            ElementState::Released => MouseButtonAction::Up,
        };
        if let (Some(webview), Some(point)) = (self.active_webview(), self.page_point(position)) {
            webview.notify_input_event(InputEvent::MouseButton(MouseButtonEvent::new(
                action,
                servo_button,
                point,
            )));
            self.cursor_over_page = true;
        }
    }

    fn on_mouse_wheel(&mut self, delta: MouseScrollDelta) {
        let Some(position) = self.cursor_physical else {
            return;
        };
        if !self.cursor_in_page_rect(position)
            || self.ui.input_mode != InputMode::Page
            || self.page_input_blocked()
        {
            return;
        }
        let (dx, dy) = match delta {
            MouseScrollDelta::LineDelta(x, y) => ((x * 76.0) as f64, (y * 40.0) as f64),
            MouseScrollDelta::PixelDelta(delta) => (delta.x, delta.y),
        };
        let Some(point) = self.page_point(position) else {
            return;
        };
        let wheel = WheelDelta {
            x: dx,
            y: dy,
            z: 0.0,
            mode: WheelMode::DeltaPixel,
        };
        let modifiers = keymap::modifiers_from_winit(self.modifiers);
        if let Some(webview) = self.active_webview() {
            webview.notify_input_event(InputEvent::Wheel(WheelEvent::new(wheel, point, modifiers)));
        }
    }

    fn on_keyboard_input(&mut self, event: &KeyEvent) {
        if self.active_internal_page().is_some() {
            return;
        }
        if !page_keyboard_enabled(
            self.ui.input_mode,
            self.has_active_dialog(),
            self.ui.palette.open,
            self.active_is_paused(),
            self.ui.renaming_container.is_some(),
        ) {
            return;
        }
        let input = keymap::keyboard_event_from_winit(event, self.modifiers);
        if let Some(webview) = self.active_webview() {
            webview.notify_input_event(input);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restored_collapsed_active_folder_stays_collapsed() {
        let mut tabs = TabList::new();
        let container = tabs.create_container("Згорнута");
        let _tab = tabs.open("T", "");
        tabs.set_container_collapsed(container, true);
        reapply_collapsed_containers(&mut tabs, &[(container, true)]);
        assert!(tabs.container(container).unwrap().collapsed);
    }

    #[test]
    fn rename_blocks_page_keyboard_and_shortcuts() {
        assert!(!page_keyboard_enabled(
            InputMode::Page,
            false,
            false,
            false,
            true
        ));
        assert!(page_keyboard_enabled(
            InputMode::Page,
            false,
            false,
            false,
            false
        ));
        assert!(!page_keyboard_enabled(
            InputMode::Address,
            false,
            false,
            false,
            false
        ));
    }

    #[test]
    fn losing_focus_or_cursor_cancels_drag() {
        assert!(window_event_cancels_drag(&WindowEvent::Focused(false)));
        assert!(window_event_cancels_drag(&WindowEvent::CursorLeft {
            device_id: winit::event::DeviceId::dummy(),
        }));
        assert!(!window_event_cancels_drag(&WindowEvent::Focused(true)));
    }
}
