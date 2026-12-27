//! Throwaway probe: load a page with the Servo engine without opening a
//! window, and save what it rendered as a PNG.
//!
//! Usage: cargo run --release --example headless -- [url] [out.png]

use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use servo::{
    EventLoopWaker, LoadStatus, RenderingContext, Servo, ServoBuilder,
    SoftwareRenderingContext, WebView, WebViewBuilder, WebViewDelegate,
};
use url::Url;
use winit::dpi::PhysicalSize;

/// Tells Servo that its event loop needs to be spun. Servo runs work on its
/// own threads, so this only sets a flag; the main thread does the spinning.
#[derive(Clone, Default)]
struct Waker(Arc<AtomicBool>);

impl EventLoopWaker for Waker {
    fn clone_box(&self) -> Box<dyn EventLoopWaker> {
        Box::new(self.clone())
    }

    fn wake(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

struct Delegate {
    loaded: Arc<AtomicBool>,
}

impl WebViewDelegate for Delegate {
    fn notify_new_frame_ready(&self, webview: WebView) {
        webview.paint();
    }

    fn notify_load_status_changed(&self, _webview: WebView, status: LoadStatus) {
        if matches!(status, LoadStatus::Complete | LoadStatus::Stopped) {
            self.loaded.store(true, Ordering::Relaxed);
        }
    }

    fn notify_crashed(&self, _webview: WebView, reason: String, _backtrace: Option<String>) {
        eprintln!("page process crashed: {reason}");
    }
}

/// Keep spinning Servo's event loop until `done` is set, or until timeout.
fn spin_until(servo: &Servo, done: &AtomicBool, what: &str) -> bool {
    let deadline = Instant::now() + Duration::from_secs(90);
    while !done.load(Ordering::Relaxed) {
        if Instant::now() > deadline {
            eprintln!("timed out waiting for {what}");
            return false;
        }
        servo.spin_event_loop();
        std::thread::sleep(Duration::from_millis(5));
    }
    true
}

fn main() {
    let args: Vec<String> = std::env::args().collect();

    // Servo runs each page in a child process, started by running this same
    // program again with these arguments.
    if args.get(1).map(String::as_str) == Some("--content-process") {
        servo::run_content_process(args[2].clone());
        return;
    }

    rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .expect("Failed to install crypto provider");
    let _ = env_logger::builder()
        .filter_level(log::LevelFilter::Warn)
        .try_init();

    let url = Url::parse(
        &args.get(1)
            .cloned()
            .unwrap_or_else(|| "https://example.com".to_string()),
    )
    .expect("invalid url");
    let out = args
        .get(2)
        .cloned()
        .unwrap_or_else(|| "probe.png".to_string());

    let rendering_context = Rc::new(
        SoftwareRenderingContext::new(PhysicalSize {
            width: 1024,
            height: 768,
        })
        .expect("Could not create software rendering context"),
    );
    rendering_context
        .make_current()
        .expect("Could not make rendering context current");

    let servo = ServoBuilder::default()
        .event_loop_waker(Box::new(Waker::default()))
        .build();

    let loaded = Arc::new(AtomicBool::new(false));
    let webview = WebViewBuilder::new(&servo, rendering_context.clone())
        .url(url.clone())
        .delegate(Rc::new(Delegate {
            loaded: loaded.clone(),
        }))
        .build();

    let started = Instant::now();
    spin_until(&servo, &loaded, "page load");
    eprintln!(
        "load finished in {:.1}s, status {:?}",
        started.elapsed().as_secs_f64(),
        webview.load_status()
    );
    eprintln!("title: {:?}", webview.page_title());
    eprintln!("url:   {:?}", webview.url().map(|url| url.to_string()));

    let shot_done = Arc::new(AtomicBool::new(false));
    let flag = shot_done.clone();
    webview.take_screenshot(None, move |result| {
        match result {
            Ok(image) => match image.save(&out) {
                Ok(()) => eprintln!(
                    "saved {out} ({}x{})",
                    image.width(),
                    image.height()
                ),
                Err(error) => eprintln!("could not save {out}: {error}"),
            },
            Err(error) => eprintln!("screenshot failed: {error:?}"),
        }
        flag.store(true, Ordering::Relaxed);
    });
    spin_until(&servo, &shot_done, "screenshot");
}
