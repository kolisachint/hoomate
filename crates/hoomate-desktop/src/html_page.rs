//! An HTML page as it is: Inkuno's native webview laid over the reader's area, served from one
//! folder (its own, so a page's pictures and styles come with it and nothing outside that folder
//! can be read). Modelled on Inkuno's `views/html_page.rs` — the same author's MIT code, reused:
//! the webview is built at the first paint, placed over its area at each paint, and hidden by
//! the app before each frame; dropping it closes the webview, and the keyboard goes back to the app.
//!
//! The webview is drawn over everything the window draws, so the page is covered (not placed) while
//! a menu, a form, the ask box or Now is open, and it starts below the notices.
//!
//! Only macOS can embed the webview in a GPUI window (`inkuno_view::embed`). Elsewhere — and
//! wherever building it fails — the page is marked failed and the document viewer falls back to
//! the page's text, read as Markdown.

use std::path::{Path, PathBuf};

#[cfg(target_os = "macos")]
use gpui::{Bounds, Pixels, canvas};
use gpui::{Context, EventEmitter, IntoElement, Render, Window, div, prelude::*};

/// What an HTML page tells the document viewer.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HtmlPageEvent {
    /// The webview could not be built: show the page's text instead.
    Failed,
    /// A key the page handed over: Escape (the keyboard goes back to the app), or a Cmd chord
    /// the page did not need, in gpui keystroke syntax.
    Keys(PageKey),
}

/// A key from the page's script, as the viewer needs it.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageKey {
    Focus,
    Key(String),
}

impl EventEmitter<HtmlPageEvent> for HtmlPage {}

#[cfg(target_os = "macos")]
pub struct HtmlPage {
    path: PathBuf,
    /// The folder the page is served from: the page reads nothing outside it.
    root: PathBuf,
    view: Option<inkuno_view::embed::Child>,
    /// Set once building the webview failed: no build is tried again for this page.
    failed: bool,
    /// The bottom edge of the notices over the page, in window points: the page starts below it.
    clear_below: f32,
}

#[cfg(target_os = "macos")]
impl Drop for HtmlPage {
    fn drop(&mut self) {
        // AppKit leaves the keyboard with nobody when the view that has it goes.
        self.focus_parent();
    }
}

#[cfg(not(target_os = "macos"))]
pub struct HtmlPage {
    path: PathBuf,
}

impl HtmlPage {
    /// The page of `path`, served from `root`. Nothing is built until the page is drawn.
    pub fn new(path: &Path, root: &Path) -> Self {
        #[cfg(target_os = "macos")]
        {
            HtmlPage {
                path: path.to_path_buf(),
                root: root.to_path_buf(),
                view: None,
                failed: false,
                clear_below: 0.,
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = root;
            HtmlPage {
                path: path.to_path_buf(),
            }
        }
    }

    /// The file this page shows.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether no webview will show this page (none here, or building failed).
    pub fn failed(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.failed
        }
        #[cfg(not(target_os = "macos"))]
        {
            true
        }
    }

    /// Where the notices over the page end; zero without any.
    pub fn set_clear_below(&mut self, edge: f32) {
        #[cfg(target_os = "macos")]
        {
            self.clear_below = edge;
        }
        #[cfg(not(target_os = "macos"))]
        let _ = edge;
    }

    /// Hides the page. The next paint of its area shows it again.
    pub fn hide(&self) {
        #[cfg(target_os = "macos")]
        if let Some(view) = &self.view {
            view.show(false);
        }
    }

    /// Gives the keyboard back to the app's window.
    pub fn focus_parent(&self) {
        #[cfg(target_os = "macos")]
        if let Some(view) = &self.view {
            view.focus_parent();
        }
    }

    /// Builds the webview if needed, then places it over `bounds` and shows it. Returns true
    /// only when the build has just failed, so the viewer is drawn again to fall back to text.
    #[cfg(target_os = "macos")]
    fn place(
        &mut self,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut just_failed = false;
        if self.view.is_none() && !self.failed {
            // The page's keys come back as messages from the event loop, which must not touch
            // gpui at once: each one is emitted as an event from a task.
            let page = cx.weak_entity();
            let async_app = cx.to_async();
            let on_message = move |message: inkuno_view::embed::Message| {
                let (page, async_app) = (page.clone(), async_app.clone());
                let key = match message {
                    inkuno_view::embed::Message::Focus => PageKey::Focus,
                    inkuno_view::embed::Message::Key(k) => PageKey::Key(k),
                };
                async_app
                    .spawn(async move |cx| {
                        let _ = page.update(cx, |_, cx| cx.emit(HtmlPageEvent::Keys(key)));
                    })
                    .detach();
            };
            match inkuno_view::embed::child(window, &self.path, &self.root, on_message) {
                Ok(view) => self.view = Some(view),
                Err(_) => {
                    self.failed = true;
                    just_failed = true;
                    cx.emit(HtmlPageEvent::Failed);
                }
            }
        }
        let Some(view) = &self.view else {
            return just_failed;
        };
        let (x, width) = (f32::from(bounds.origin.x), f32::from(bounds.size.width));
        let bottom = f32::from(bounds.origin.y) + f32::from(bounds.size.height);
        let top = f32::from(bounds.origin.y).max(self.clear_below);
        if width <= 0. || bottom <= top {
            view.show(false);
            return just_failed;
        }
        view.place(
            f64::from(x),
            f64::from(top),
            f64::from(width),
            f64::from(bottom - top),
        );
        view.show(true);
        just_failed
    }
}

#[cfg(target_os = "macos")]
impl Render for HtmlPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.failed {
            // The viewer draws the page's text instead (it hears `Failed`); nothing to show here.
            return div().size_full().into_any_element();
        }
        // The canvas has no drawing of its own: its paint places the webview over its bounds.
        let page = cx.entity();
        div()
            .size_full()
            .child(
                canvas(
                    move |bounds, window, cx| {
                        page.update(cx, |page, cx| {
                            if page.place(bounds, window, cx) {
                                cx.notify();
                            }
                        })
                    },
                    |_, _, _, _| {},
                )
                .size_full(),
            )
            .into_any_element()
    }
}

#[cfg(not(target_os = "macos"))]
impl Render for HtmlPage {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full()
    }
}
