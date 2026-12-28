//! Small compatibility shims injected into pages through Servo's
//! `UserContentManager`.
//!
//! Servo 0.9's Stylo build does not parse CSS `@container` rules. Google's
//! search results page lays out its header, results column and right-hand
//! knowledge panel with `@container srp (...)` queries, so without them the
//! fixed left AI rail overlaps the results and the knowledge panel stays
//! hidden.
//!
//! Every `@container srp (...)` rule lives in inline `<style>` elements and
//! the only `srp` container is the document body, whose width in Servo equals
//! the viewport width. Translating those queries in place to equivalent
//! `@media (...)` queries therefore reproduces Google's intended layout.

/// Script run at document start (when `<head>` is created) in every WebView.
/// It is a no-op outside Google search pages and rewrites `@container srp` to
/// `@media` in `<style>` elements, including tags added later by page
/// scripts. It also asks Servo to repaint around DOM ready and load:
/// re-parsing the styles can leave some inline SVG icons (for example the
/// "show more" chevron) unpainted until the next layout change.
pub const GOOGLE_CONTAINER_QUERY_SCRIPT: &str = r#"(function () {
  'use strict';
  if (!/(^|\.)google\.[a-z]{2,3}(\.[a-z]{2})?$/i.test(location.hostname)) {
    return;
  }
  if (location.pathname.indexOf('/search') !== 0) {
    return;
  }
  var refreshTimer = 0;
  function refreshPaint() {
    var body = document.body;
    if (!body || !body.style) return;
    var x = window.scrollX || 0;
    var y = window.scrollY || 0;
    var display = body.style.display;
    body.style.display = 'none';
    void body.offsetHeight;
    body.style.display = display;
    if (x || y) window.scrollTo(x, y);
  }
  function scheduleRefresh() {
    if (document.readyState !== 'complete' || refreshTimer) return;
    refreshTimer = setTimeout(function () {
      refreshTimer = 0;
      refreshPaint();
    }, 50);
  }
  function fix(style) {
    if (!style || style.nodeName !== 'STYLE') return;
    var text = style.textContent;
    if (!text || text.indexOf('@container') === -1) return;
    var next = text.replace(/@container\s+srp\b/gi, '@media');
    if (next !== text) {
      style.textContent = next;
      scheduleRefresh();
    }
  }
  function scan(node) {
    if (!node) return;
    if (node.nodeType === 1) {
      if (node.nodeName === 'STYLE') {
        fix(node);
      } else if (node.querySelectorAll) {
        var styles = node.querySelectorAll('style');
        for (var i = 0; i < styles.length; i++) fix(styles[i]);
      }
    } else if (node.nodeType === 3 && node.parentNode) {
      fix(node.parentNode);
    }
  }
  scan(document.documentElement);
  var observer = new MutationObserver(function (mutations) {
    for (var i = 0; i < mutations.length; i++) {
      var m = mutations[i];
      if (m.type === 'characterData') {
        scan(m.target);
      } else {
        for (var j = 0; j < m.addedNodes.length; j++) scan(m.addedNodes[j]);
      }
    }
  });
  observer.observe(document, { childList: true, subtree: true, characterData: true });
  if (document.readyState === 'complete') {
    refreshPaint();
  } else {
    document.addEventListener('DOMContentLoaded', refreshPaint, { once: true });
    window.addEventListener('load', refreshPaint, { once: true });
  }
})();"#;
