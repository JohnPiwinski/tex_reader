//! The browser build: start-up, the file picker and the clipboard. The page
//! (web/index.html) supplies two small JavaScript functions; everything
//! else is the same Rust as on the phone.

use std::cell::RefCell;

use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    /// Opens the browser's file picker; the page calls `tex_reader_open`
    /// with the chosen file.
    #[wasm_bindgen(js_namespace = window, js_name = texReaderPickFile)]
    fn js_pick_file();
    /// Writes text to the clipboard (navigator.clipboard).
    #[wasm_bindgen(js_namespace = window, js_name = texReaderCopy)]
    fn js_copy(text: &str);
}

type OpenFn = Box<dyn Fn(String, String)>;

thread_local! {
    static ON_OPEN: RefCell<Option<OpenFn>> = const { RefCell::new(None) };
}

pub fn pick_file() {
    js_pick_file();
}

pub fn copy_to_clipboard(text: &str) {
    js_copy(text);
}

pub fn on_file_opened(f: impl Fn(String, String) + 'static) {
    ON_OPEN.with(|c| *c.borrow_mut() = Some(Box::new(f)));
}

/// Called by the page with a file the user picked (or dropped).
#[wasm_bindgen]
pub fn tex_reader_open(name: String, text: String) {
    ON_OPEN.with(|c| {
        if let Some(f) = c.borrow().as_ref() {
            f(name, text);
        }
    });
}

#[wasm_bindgen(start)]
pub fn start() {
    std::panic::set_hook(Box::new(|info| {
        web_log(&format!("TeX Reader panicked: {info}"));
    }));
    if let Err(e) = crate::run(crate::SAMPLE.to_string(), crate::SAMPLE_TITLE) {
        web_log(&format!("TeX Reader couldn't start: {e}"));
    }
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console, js_name = error)]
    fn web_log(s: &str);
    #[wasm_bindgen(js_namespace = console, js_name = log)]
    pub fn console_log(s: &str);
}
