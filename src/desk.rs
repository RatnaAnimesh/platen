//! An editor running inside a part of Platen's window, in the web view the system has. See `craft`.

use crate::craft::Build;
use std::path::Path;

/// What the editor has to say.
#[derive(Debug)]
pub enum Said {
    /// It runs and can be given files. `live` means it also shows unsaved work.
    Ready {
        live: bool,
    },
    /// Whether closing it would lose something.
    Unsaved(bool),
    /// A PNG of unsaved work.
    Draft {
        name: String,
        png: Vec<u8>,
    },
    /// The file holds what is on screen again.
    Settled {
        name: String,
    },
    Save {
        name: String,
        data: Vec<u8>,
    },
    /// Copy, cut or paste was pressed: hand it to `Desk::key`.
    Key(String),
    /// A link to a page outside was clicked.
    Link(String),
    Failed(String),
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
fn hear(message: &str) -> Option<Said> {
    use base64::Engine as _;
    #[derive(serde::Deserialize)]
    struct Message {
        what: String,
        name: String,
        body: String,
    }
    let Message { what, name, body } = serde_json::from_str(message).ok()?;
    let data = || base64::prelude::BASE64_STANDARD.decode(&body).ok();
    Some(match what.as_str() {
        "ready" => Said::Ready { live: !body.is_empty() },
        "unsaved" => Said::Unsaved(!body.is_empty()),
        "draft" => Said::Draft { name, png: data()? },
        "settled" => Said::Settled { name },
        "save" => Said::Save { data: data()?, name },
        "key" => Said::Key(name),
        "failed" => Said::Failed(body),
        _ => return None,
    })
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
mod real {
    use super::*;
    use crate::craft;
    use wry::dpi::{LogicalPosition, LogicalSize};
    use wry::http::Response;
    use wry::raw_window_handle::HasWindowHandle;
    use wry::{BackgroundThrottlingPolicy, NewWindowResponse, Rect, WebContext, WebView, WebViewBuilder};

    pub struct Desk {
        view: WebView,
        _context: WebContext, // the view lives off it
    }

    fn rect([x, y, w, h]: [f32; 4]) -> Rect {
        Rect { position: LogicalPosition::new(x, y).into(), size: LogicalSize::new(w, h).into() }
    }

    impl Desk {
        /// Start an editor that was fetched into `tools`, at a place in the window: left, top, width, height.
        /// It sees the files in `art` and nothing else.
        pub fn new(
            window: &impl HasWindowHandle,
            build: &Build,
            tools: &Path,
            art: &Path,
            at: [f32; 4],
            tell: impl Fn(Said) + Clone + 'static,
        ) -> Result<Self, String> {
            let home = build.find(tools).ok_or_else(|| format!("{} is not here yet", build.editor.name))?;
            // Each editor is a site of its own, so each keeps its own preferences.
            let scheme = build.editor.name.to_lowercase();
            let own = [format!("{scheme}://localhost"), format!("http://{scheme}.localhost"), "blob:".into()];
            let outside = |url: &str, tell: &dyn Fn(Said)| {
                if url.starts_with("https://") {
                    tell(Said::Link(url.into()));
                }
            };
            let (art, tell2, tell3) = (art.to_path_buf(), tell.clone(), tell.clone());
            let mut context = WebContext::new(Some(tools.join("web")));
            let view = WebViewBuilder::new_with_web_context(&mut context)
                .with_custom_protocol(scheme.clone(), move |_, request| {
                    let (status, (body, kind)) = match craft::serve(&home, &art, request.uri().path()) {
                        Some(file) => (200, file),
                        None => (404, (vec![], "text/plain")),
                    };
                    let answer = Response::builder().status(status).header("Content-Type", kind);
                    let answer = answer.header("Content-Security-Policy", craft::POLICY);
                    answer.header("Cache-Control", "no-store").body(body.into()).expect("plain headers")
                })
                .with_initialization_script(craft::SCRIPT)
                .with_ipc_handler(move |m| _ = hear(m.body()).map(&tell))
                .with_navigation_handler(move |url| {
                    let stays = own.iter().any(|o| url.starts_with(o.as_str()));
                    if !stays {
                        outside(&url, &tell2);
                    }
                    stays
                })
                .with_new_window_req_handler(move |url, _| {
                    outside(&url, &tell3);
                    NewWindowResponse::Deny
                })
                .with_background_throttling(BackgroundThrottlingPolicy::Disabled)
                .with_clipboard(true)
                .with_accept_first_mouse(true)
                .with_background_color((38, 38, 38, 255))
                .with_url(format!("{scheme}://localhost/"))
                .with_bounds(rect(at))
                .build_as_child(window);
            let view = view.map_err(|e| format!("{} cannot open in this window: {e}", build.editor.name))?;
            Ok(Self { view, _context: context })
        }

        fn run(&self, script: &str) {
            let _ = self.view.evaluate_script(script); // the page says itself when something goes wrong
        }

        /// Open a file of the art folder.
        pub fn open(&self, name: &str) {
            self.run(&format!("platenOpen({})", serde_json::json!(name)));
        }

        /// Do what a key is for that the page cannot do by itself.
        pub fn key(&self, what: &str) {
            self.run(&format!("document.execCommand({})", serde_json::json!(what)));
        }

        pub fn place(&self, at: [f32; 4]) {
            let _ = self.view.set_bounds(rect(at));
        }

        pub fn show(&self, on: bool) {
            let _ = self.view.set_visible(on);
        }

        /// Typing goes to the rest of the window again.
        pub fn leave(&self) {
            let _ = self.view.focus_parent();
        }

        /// For trying it out.
        #[doc(hidden)]
        pub fn try_out(&self, script: &str) {
            self.run(script);
        }
    }
}
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub use real::Desk;

/// Nowhere else is there one, and `craft::HERE` says so.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub enum Desk {}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
impl Desk {
    pub fn new<W>(
        _: &W,
        build: &Build,
        _: &Path,
        _: &Path,
        _: [f32; 4],
        _: impl Fn(Said) + Clone + 'static,
    ) -> Result<Self, String> {
        Err(format!("{} opens in a window of its own here", build.editor.name))
    }
    pub fn open(&self, _: &str) {}
    pub fn key(&self, _: &str) {}
    pub fn place(&self, _: [f32; 4]) {}
    pub fn show(&self, _: bool) {}
    pub fn leave(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_page_says_is_understood_or_ignored() {
        let said = |m: &str| hear(m).map(|s| format!("{s:?}")).unwrap_or_default();
        assert_eq!(said(r#"{"what":"ready","name":"","body":"live"}"#), "Ready { live: true }");
        assert_eq!(
            said(r#"{"what":"save","name":"a.svg","body":"aGk="}"#),
            r#"Save { name: "a.svg", data: [104, 105] }"#
        );
        for junk in ["", "{}", r#"{"what":"save","name":"a.svg","body":"%%"}"#, r#"{"what":"x","name":"","body":""}"#] {
            assert_eq!(said(junk), "", "{junk}");
        }
    }
}
