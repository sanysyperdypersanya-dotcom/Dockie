//! Bridge between the browser app and Servo's callbacks.
//!
//! Every `WebViewDelegate` callback merely pushes an [`EngineEvent`] into a
//! queue. The app drains the queue on the main thread after
//! `Servo::spin_event_loop()` returns, so callbacks never touch browser state
//! while the engine is in the middle of a paint or a navigation.

use std::cell::RefCell;
use std::rc::Rc;

use servo::{
    CreateNewWebViewRequest, EmbedderControl, EmbedderControlId, LoadStatus, NavigationRequest,
    WebView, WebViewDelegate, WebViewId,
};
use url::Url;

pub enum EngineEvent {
    /// A new frame has been rendered and waits to be painted.
    NewFrame(WebViewId),
    UrlChanged(WebViewId, Url),
    TitleChanged(WebViewId, Option<String>),
    LoadStatusChanged(WebViewId, LoadStatus),
    /// The page closed itself (for example via `window.close()`).
    Closed(WebViewId),
    Crashed(WebViewId, String),
    /// The page wants to open a new window (`window.open`, `target="_blank"`).
    CreateNew(WebViewId, CreateNewWebViewRequest),
    ShowControl(WebViewId, EmbedderControl),
    HideControl(WebViewId, EmbedderControlId),
    /// A local link on the built-in start page asked to open the data folder.
    OpenDataDir,
}

#[derive(Clone, Default)]
pub struct EventQueue(Rc<RefCell<Vec<EngineEvent>>>);

impl EventQueue {
    pub fn push(&self, event: EngineEvent) {
        self.0.borrow_mut().push(event);
    }

    pub fn take(&self) -> Vec<EngineEvent> {
        std::mem::take(&mut *self.0.borrow_mut())
    }
}

pub struct Delegate {
    queue: EventQueue,
}

impl Delegate {
    pub fn new(queue: EventQueue) -> Rc<Self> {
        Rc::new(Self { queue })
    }
}

impl WebViewDelegate for Delegate {
    /// The start page footer links to `dockie://open-data` to reveal the local
    /// data folder. Intercept that one built-in action and allow every other
    /// page-initiated navigation to continue as usual.
    fn request_navigation(&self, _webview: WebView, request: NavigationRequest) {
        if request.url.scheme() == "dockie" && request.url.host_str() == Some("open-data") {
            request.deny();
            self.queue.push(EngineEvent::OpenDataDir);
        } else {
            request.allow();
        }
    }

    fn notify_url_changed(&self, webview: WebView, url: Url) {
        self.queue.push(EngineEvent::UrlChanged(webview.id(), url));
    }

    fn notify_page_title_changed(&self, webview: WebView, title: Option<String>) {
        self.queue.push(EngineEvent::TitleChanged(webview.id(), title));
    }

    fn notify_load_status_changed(&self, webview: WebView, status: LoadStatus) {
        self.queue
            .push(EngineEvent::LoadStatusChanged(webview.id(), status));
    }

    fn notify_new_frame_ready(&self, webview: WebView) {
        self.queue.push(EngineEvent::NewFrame(webview.id()));
    }

    fn notify_closed(&self, webview: WebView) {
        self.queue.push(EngineEvent::Closed(webview.id()));
    }

    fn notify_crashed(&self, webview: WebView, reason: String, _backtrace: Option<String>) {
        self.queue
            .push(EngineEvent::Crashed(webview.id(), reason));
    }

    fn request_create_new(&self, parent: WebView, request: CreateNewWebViewRequest) {
        self.queue
            .push(EngineEvent::CreateNew(parent.id(), request));
    }

    fn show_embedder_control(&self, webview: WebView, control: EmbedderControl) {
        self.queue
            .push(EngineEvent::ShowControl(webview.id(), control));
    }

    fn hide_embedder_control(&self, webview: WebView, control_id: EmbedderControlId) {
        self.queue
            .push(EngineEvent::HideControl(webview.id(), control_id));
    }
}
