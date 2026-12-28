//! Bridge between the browser app and Servo's callbacks.
//!
//! Every `WebViewDelegate` callback merely pushes an [`EngineEvent`] into a
//! queue. The app drains the queue on the main thread after
//! `Servo::spin_event_loop()` returns, so callbacks never touch browser state
//! while the engine is in the middle of a paint or a navigation.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

use dockie::adblock::{self, AdBlocker};
use servo::{
    CreateNewWebViewRequest, EmbedderControl, EmbedderControlId, LoadStatus, NavigationRequest,
    WebResourceLoad, WebResourceResponse, WebView, WebViewDelegate, WebViewId,
};
use url::Url;

pub enum EngineEvent {
    /// A new frame has been rendered and waits to be painted.
    NewFrame(WebViewId),
    UrlChanged(WebViewId, Url),
    TitleChanged(WebViewId, Option<String>),
    LoadStatusChanged(WebViewId, LoadStatus),
    /// Ad/tracker counter changed for `WebViewId` (request blocked or reset on
    /// a new main-frame document).
    BlockedChanged(WebViewId),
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

/// True when `next` is a different document URL, not just a fragment change
/// on the current document (for example `#section`).
fn document_changed(previous: &str, next: &str) -> bool {
    fn strip_fragment(url: &str) -> &str {
        url.split('#').next().unwrap_or(url)
    }
    strip_fragment(previous) != strip_fragment(next)
}

/// Ad-block state shared between the UI/app and Servo callbacks.
pub struct BlockerShared {
    pub blocker: AdBlocker,
    pub blocked_by_webview: HashMap<WebViewId, u64>,
    pub blocked_total: u64,
    pub rule_count: usize,
    pub filters_warning: Option<String>,
    last_urls: HashMap<WebViewId, String>,
}

impl BlockerShared {
    pub fn new(data_dir: &Path, enabled: bool) -> Self {
        let (blocker, filters_warning) = AdBlocker::load(data_dir, enabled);
        let rule_count = blocker.rule_count();
        Self {
            blocker,
            blocked_by_webview: HashMap::new(),
            blocked_total: 0,
            rule_count,
            filters_warning,
            last_urls: HashMap::new(),
        }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.blocker.set_enabled(enabled);
    }

    pub fn reload(&mut self, data_dir: &Path) {
        let enabled = self.blocker.enabled();
        let (blocker, filters_warning) = AdBlocker::load(data_dir, enabled);
        self.rule_count = blocker.rule_count();
        self.filters_warning = filters_warning;
        self.blocker = blocker;
    }

    pub fn blocked_for(&self, id: WebViewId) -> u64 {
        self.blocked_by_webview.get(&id).copied().unwrap_or(0)
    }

    pub fn reset_page(&mut self, id: WebViewId) -> u64 {
        self.blocked_by_webview.remove(&id).unwrap_or(0)
    }

    /// Resets the per-page counter whenever the top-level document changes,
    /// including Back/Forward restorations that don't fetch a new document.
    pub fn note_url_change(&mut self, id: WebViewId, url: &str) -> bool {
        let previous = self.last_urls.insert(id, url.to_string());
        let changed = previous
            .as_deref()
            .is_none_or(|previous| document_changed(previous, url));
        changed && self.reset_page(id) > 0
    }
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
    blocker: Rc<RefCell<BlockerShared>>,
}

impl Delegate {
    pub fn new(queue: EventQueue, blocker: Rc<RefCell<BlockerShared>>) -> Rc<Self> {
        Rc::new(Self { queue, blocker })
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

    /// Network-level ad/tracker blocking. Main-frame navigations are never
    /// blocked; blocked subresources are cancelled (network error).
    fn load_web_resource(&self, webview: WebView, load: WebResourceLoad) {
        let request = load.request();
        let is_main_frame = request.is_for_main_frame;
        let url = request.url.clone().into_url();
        let (blocked, changed) = {
            let mut shared = self.blocker.borrow_mut();
            if is_main_frame {
                let previous = shared.reset_page(webview.id());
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
            log::debug!("adblock: blocked {url}");
            self.queue.push(EngineEvent::BlockedChanged(webview.id()));
            load.intercept(WebResourceResponse::new(url)).cancel();
        } else if changed {
            self.queue.push(EngineEvent::BlockedChanged(webview.id()));
        }
    }

    fn notify_url_changed(&self, webview: WebView, url: Url) {
        let reset = {
            let mut shared = self.blocker.borrow_mut();
            shared.note_url_change(webview.id(), url.as_str())
        };
        if reset {
            self.queue.push(EngineEvent::BlockedChanged(webview.id()));
        }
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

#[cfg(test)]
mod tests {
    use super::document_changed;

    #[test]
    fn document_change_ignores_fragment_only_changes() {
        assert!(document_changed("https://a.example/x", "https://b.example/y"));
        assert!(document_changed("https://a.example/x", "https://a.example/y"));
        assert!(!document_changed("https://a.example/x#a", "https://a.example/x#b"));
        assert!(!document_changed("https://a.example/x", "https://a.example/x"));
        assert!(document_changed("", "https://a.example/x"));
    }
}
