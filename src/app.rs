//! The browser application: window, event routing, tabs, history, bookmarks
//! and persistence. Engine callbacks are queued in `engine.rs` and handled in
//! `pump()`, after `Servo::spin_event_loop()` has returned.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use egui_glow::EguiGlow;
use euclid::{Point2D, Scale, Size2D};
use servo::{
    DevicePoint, EventLoopWaker, InputEvent, LoadStatus, MouseButton as ServoMouseButton,
    MouseButtonAction, MouseButtonEvent, MouseLeftViewportEvent, MouseMoveEvent,
    OffscreenRenderingContext, Opts, Preferences, RenderingContext, Servo, ServoBuilder, WebView,
    WebViewBuilder, WebViewId, WheelDelta, WheelEvent, WheelMode, WindowRenderingContext,
};
use dockie::address_input;
use dockie::bookmarks::Bookmarks;
use dockie::history::{self, History};
use dockie::prefs::Prefs;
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

use crate::cookies_bridge;
use crate::engine::{Delegate, EngineEvent, EventQueue};
use crate::keymap;
use crate::start_page;
use crate::ui::dialogs::{self, DialogEntry, DialogKind};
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

/// Where `prefs.json`, `history.json`, `bookmarks.json` and `cookies.json`
/// live. `DOCKIE_DATA_DIR` overrides `%APPDATA%\Dockie` (handy for tests).
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("DOCKIE_DATA_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        if !appdata.is_empty() {
            return PathBuf::from(appdata).join("Dockie");
        }
    }
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(".dockie")
}

/// UI font: egui's defaults plus Segoe UI (and Segoe UI Symbol for ★ ☆ ↻ ← →)
/// when they exist on this Windows installation.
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
    fonts
}

fn page_physical_size(inner: PhysicalSize<u32>, pixels_per_point: f32) -> PhysicalSize<u32> {
    let chrome_points = ui::TOOLBAR_HEIGHT + ui::TABS_HEIGHT;
    let chrome_px = (chrome_points * pixels_per_point).round() as u32;
    PhysicalSize::new(
        inner.width.max(1),
        inner.height.saturating_sub(chrome_px).max(1),
    )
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
    /// Tabs whose page must be painted again before the next blit.
    dirty_pages: HashSet<u64>,
    dialogs: Vec<DialogEntry>,
    ui: UiState,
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
            options.fallback_theme = egui::Theme::Light;
        });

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

        let events = EventQueue::default();
        let delegate = Delegate::new(events.clone());

        let now = unix_now();
        cookies_bridge::restore(&servo, &data_dir, now);
        let history = History::load_from(&data_dir.join("history.json"));
        let bookmarks = Bookmarks::load_from(&data_dir.join("bookmarks.json"));

        let mut running = Running {
            servo,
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
            dirty_pages: HashSet::new(),
            dialogs: Vec::new(),
            ui: UiState::default(),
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

        // Each address given on the command line opens in its own tab; with
        // no addresses the browser starts with one tab showing the start page.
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
                    if self.tabs.active_id() == Some(tab_id) {
                        self.dirty_pages.insert(tab_id);
                        self.needs_redraw = true;
                    }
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
            },
            EngineEvent::TitleChanged(id, title) => {
                let Some(tab_id) = self.tab_for_webview(id) else {
                    return;
                };
                let title = title.unwrap_or_default();
                self.tabs.set_title(tab_id, &title);
                if self.tabs.active_id() == Some(tab_id) {
                    let url = self.tab_url(tab_id);
                    if history::is_web_url(&url) && self.history.update_title(&url, &title) {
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

    /// True when the page under the pointer must ignore mouse input: the
    /// address suggestions popup or a dialog is in the way.
    fn page_input_blocked(&self) -> bool {
        self.ui.suggestions_open || self.has_active_dialog()
    }

    /// Shows the webview of the active tab and hides all others.
    fn sync_visibility(&mut self) {
        let active = self.tabs.active_id();
        let page_has_focus = self.ui.input_mode == InputMode::Page;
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

    fn open_new_tab(&mut self) {
        log::debug!("opening a new tab with the start page");
        let start = start_page::start_url(self.bookmarks.items());
        match Url::parse(&start) {
            Ok(url) => self.open_tab(url, "Нова вкладка"),
            Err(error) => log::error!("start page URL is invalid: {error}"),
        }
    }

    fn open_tab(&mut self, url: Url, title: &str) {
        let pixels_per_point = self.window.scale_factor() as f32;
        let webview = WebViewBuilder::new(&self.servo, self.offscreen.clone())
            .url(url)
            .hidpi_scale_factor(Scale::new(pixels_per_point))
            .delegate(self.delegate.clone())
            .build();
        let tab_id = self.tabs.open(title, "");
        self.webviews.insert(tab_id, webview);
        self.dirty_pages.insert(tab_id);
        self.activate_tab(tab_id);
    }

    /// Makes `tab_id` the active tab and brings the whole UI in sync with it.
    fn activate_tab(&mut self, tab_id: u64) {
        if !self.tabs.activate_id(tab_id) {
            return;
        }
        self.ui.input_mode = InputMode::Page;
        self.ui.address_dirty = false;
        self.ui.focus_address = false;
        self.ui.suggestions.clear();
        self.ui.suggestion_index = None;
        self.ui.suggestions_open = false;
        let url = self.tab_url(tab_id);
        self.ui.address_text = url.clone();
        self.ui.synced_url = url;
        self.cursor_over_page = false;
        self.gui.egui_ctx.memory_mut(|memory| memory.stop_text_input());
        self.sync_visibility();
        self.dirty_pages.insert(tab_id);
        self.update_window_title();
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
        self.dialogs.retain(|dialog| dialog.tab_id != tab_id);
        match self.tabs.active_id() {
            Some(active) => {
                self.ui.input_mode = InputMode::Page;
                self.ui.address_dirty = false;
                self.ui.focus_address = false;
                self.ui.suggestions.clear();
                self.ui.suggestion_index = None;
                self.ui.suggestions_open = false;
                let url = self.tab_url(active);
                self.ui.address_text = url.clone();
                self.ui.synced_url = url;
                self.cursor_over_page = false;
                self.gui.egui_ctx.memory_mut(|memory| memory.stop_text_input());
                self.sync_visibility();
                self.dirty_pages.insert(active);
                self.update_window_title();
                self.window.request_redraw();
            },
            None => {
                self.exit_requested = true;
            },
        }
        drop(removed);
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

    fn save_history(&self) {
        if let Err(error) = self.history.save_to(&self.data_dir.join("history.json")) {
            log::warn!("could not save history: {error}");
        }
    }

    fn record_history_for(&mut self, tab_id: u64) {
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
            let path = self.data_dir.join("history.json");
            if let Err(error) = self.history.save_to(&path) {
                log::warn!("could not save history: {error}");
            }
        }
    }

    /// Called on exit: stores cookies, prefs, history and bookmarks.
    fn shutdown(&mut self) {
        let now = unix_now();
        cookies_bridge::save(&self.servo, &self.data_dir, now);
        let prefs_path = self.data_dir.join("prefs.json");
        if let Err(error) = self.prefs.save_to(&prefs_path) {
            log::warn!("could not save prefs: {error}");
        }
        if let Err(error) = self.history.save_to(&self.data_dir.join("history.json")) {
            log::warn!("could not save history: {error}");
        }
        if let Err(error) = self.bookmarks.save_to(&self.data_dir.join("bookmarks.json")) {
            log::warn!("could not save bookmarks: {error}");
        }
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
        self.gui.egui_ctx.memory_mut(|memory| memory.stop_text_input());
        if let Some(webview) = self.active_webview() {
            webview.set_focused(true);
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

    fn navigate_active(&mut self, url_str: &str) {
        let Some(tab_id) = self.tabs.active_id() else {
            return;
        };
        let Ok(url) = Url::parse(url_str) else {
            log::warn!("cannot open {url_str:?}: not a valid URL");
            return;
        };
        self.ui.address_text = url.to_string();
        self.ui.address_dirty = false;
        self.ui.suggestions.clear();
        self.ui.suggestion_index = None;
        self.ui.suggestions_open = false;
        self.ui.input_mode = InputMode::Page;
        self.gui.egui_ctx.memory_mut(|memory| memory.stop_text_input());
        if let Some(webview) = self.webviews.get(&tab_id) {
            webview.set_focused(true);
            webview.load(url);
        }
    }

    fn reload_active(&mut self) {
        self.ui.address_dirty = false;
        if let Some(webview) = self.active_webview() {
            webview.reload();
        }
    }

    fn go_back(&mut self) {
        self.ui.address_dirty = false;
        if let Some(webview) = self.active_webview() {
            if webview.can_go_back() {
                webview.go_back(1);
            }
        }
    }

    fn go_forward(&mut self) {
        self.ui.address_dirty = false;
        if let Some(webview) = self.active_webview() {
            if webview.can_go_forward() {
                webview.go_forward(1);
            }
        }
    }

    fn toggle_bookmark(&mut self) {
        let Some(tab) = self.tabs.active() else {
            return;
        };
        if tab.url.is_empty() {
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
            UiAction::NewTab => self.open_new_tab(),
            UiAction::ToggleBookmark => self.toggle_bookmark(),
            UiAction::FocusPage => self.enter_page_mode(),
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
        let can_bookmark = !current_url.is_empty();
        let bookmarked = can_bookmark && self.bookmarks.contains(&current_url);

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
                ..
            } = self;

            gui.run(window, |ui_root| {
                // Toolbar + tab strip.
                let suggestions_open = ui::toolbar(
                    ui_root,
                    ui,
                    can_go_back,
                    can_go_forward,
                    bookmarked,
                    can_bookmark,
                    bookmarks,
                    history,
                    &prefs.search_url,
                    &mut actions,
                );
                ui.suggestions_open = suggestions_open;
                ui::tab_strip(ui_root, tabs, Some(active_tab), &mut actions);

                // The rest of the window is the page.
                let page_rect = ui_root.available_rect_before_wrap();
                egui::CentralPanel::no_frame().show_inside(ui_root, |_ui| {});
                ui.page_rect = page_rect;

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

                // Blit the painted page under the panels and dialogs.
                if let Some(render_to_parent) = offscreen.render_to_parent_callback() {
                    ui_root
                        .ctx()
                        .layer_painter(egui::LayerId::background())
                        .add(egui::PaintCallback {
                            rect: page_rect,
                            callback: Arc::new(egui_glow::CallbackFn::new(move |info, painter| {
                                let clip = info.viewport_in_pixels();
                                let rect_in_parent = euclid::Rect::new(
                                    Point2D::new(clip.left_px, clip.from_bottom_px),
                                    Size2D::new(clip.width_px, clip.height_px),
                                );
                                render_to_parent(painter.gl(), rect_in_parent);
                            })),
                        });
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
        if self.ui.input_mode != InputMode::Page || self.has_active_dialog() {
            return;
        }
        let input = keymap::keyboard_event_from_winit(event, self.modifiers);
        if let Some(webview) = self.active_webview() {
            webview.notify_input_event(input);
        }
    }
}
