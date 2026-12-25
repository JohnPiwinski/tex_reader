//! The reader app: Slint chrome around a reading view drawn by reader-core.
//!
//! Runs on Android (NativeActivity, no Java or Kotlin of our own) and on the
//! desktop (winit). The same code handles both; only the entry point differs.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use reader_core::layout::PAGE_PADDING;
use reader_core::{Document, Engine, Hit, HitKind, OutlineEntry, Renderer, Theme, Viewport};
use slint::{ComponentHandle, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};

slint::include_modules!();

/// The sample chapters bundled into the app (there's no file picker yet).
pub const SAMPLE: &str = concat!(
    include_str!("../../../samples/chapter.md"),
    "\n\n",
    include_str!("../../../samples/chapter4.md")
);

const MIN_ZOOM: f32 = 0.5;
const MAX_ZOOM: f32 = 4.0;
/// A press that moves less than this (logical px) is a tap.
const TAP_SLOP: f32 = 8.0;

struct Drag {
    start: (f32, f32),
    last_y: f32,
    last_t: Instant,
    moved: f32,
    velocity: f32,
}

struct Pinch {
    zoom0: f32,
}

/// Everything about the reading view. Lives in the UI thread.
pub struct Reader {
    engine: Engine,
    pub doc: Document,
    /// Every heading, for the table of contents.
    pub outline: Vec<OutlineEntry>,
    renderer: Renderer,
    /// 1.0 = reference font size (16 logical px).
    pub zoom: f32,
    /// Document y at the top of the view, in layout units.
    pub scroll: f32,
    /// Page area in logical px, and the device pixel ratio.
    pub view: (f32, f32),
    pub dpr: f32,
    canvas: tiny_skia::Pixmap,
    drag: Option<Drag>,
    pinch: Option<Pinch>,
    /// Fling velocity in logical px per second.
    fling: f32,
    dirty: bool,
    pub last_relayout_ms: f64,
    pub last_draw_ms: f64,
}

impl Reader {
    pub fn new(source: String, view: (f32, f32), dpr: f32) -> Self {
        let mut engine = Engine::new();
        let width = view.0.max(100.0) - 2.0 * PAGE_PADDING;
        let doc = Document::new(&mut engine, source, width);
        let outline = doc.outline();
        Reader {
            engine,
            doc,
            outline,
            renderer: Renderer::new(),
            zoom: 1.0,
            scroll: 0.0,
            view,
            dpr,
            canvas: tiny_skia::Pixmap::new(1, 1).unwrap(),
            drag: None,
            pinch: None,
            fling: 0.0,
            dirty: true,
            last_relayout_ms: 0.0,
            last_draw_ms: 0.0,
        }
    }

    pub fn open(&mut self, source: String) {
        let w = self.column_width(self.zoom);
        self.doc = Document::new(&mut self.engine, source, w);
        self.outline = self.doc.outline();
        let theme = self.renderer.theme();
        self.renderer = Renderer::new();
        self.renderer.set_theme(theme);
        self.scroll = 0.0;
        self.dirty = true;
    }

    /// Column width in layout units at a zoom.
    fn column_width(&self, zoom: f32) -> f32 {
        self.view.0.max(100.0) / zoom - 2.0 * PAGE_PADDING
    }

    fn view_height_units(&self) -> f32 {
        self.view.1 / self.zoom
    }

    fn clamp_scroll(&mut self) {
        let max = (self.doc.total_height - self.view_height_units()).max(0.0);
        self.scroll = self.scroll.clamp(0.0, max);
    }

    /// The page area changed size (window resize, rotation, panel opened).
    pub fn resize(&mut self, view: (f32, f32), dpr: f32) {
        if (view.0 - self.view.0).abs() < 0.5
            && (view.1 - self.view.1).abs() < 0.5
            && (dpr - self.dpr).abs() < 1e-3
        {
            return;
        }
        let anchor = self.scroll;
        self.view = view;
        self.dpr = dpr;
        let visible = self.scroll..self.scroll + self.view_height_units();
        let t = Instant::now();
        self.scroll = self
            .doc
            .set_width(self.column_width(self.zoom), visible, anchor);
        self.last_relayout_ms = t.elapsed().as_secs_f64() * 1000.0;
        self.clamp_scroll();
        self.dirty = true;
    }

    /// Zoom to `zoom`, keeping the content at view-y `anchor` (logical px)
    /// where it is on screen.
    pub fn set_zoom(&mut self, zoom: f32, anchor: f32) {
        let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        if (zoom - self.zoom).abs() < 1e-4 {
            return;
        }
        let anchor_doc = self.scroll + anchor / self.zoom;
        let visible = self.scroll..self.scroll + self.view_height_units();
        let t = Instant::now();
        let new_anchor = self
            .doc
            .set_width(self.column_width(zoom), visible, anchor_doc);
        self.last_relayout_ms = t.elapsed().as_secs_f64() * 1000.0;
        self.zoom = zoom;
        self.scroll = new_anchor - anchor / zoom;
        self.clamp_scroll();
        self.dirty = true;
    }

    /// Jump so the heading of table-of-contents entry `i` is at the top.
    pub fn jump_to_section(&mut self, i: usize) {
        let Some(entry) = self.outline.get(i) else {
            return;
        };
        // Positions of far-away blocks may still be estimates after a zoom;
        // make them exact first (well under a millisecond for a chapter).
        self.doc.settle();
        self.fling = 0.0;
        self.drag = None;
        self.scroll = self.doc.top_of(entry.block);
        self.clamp_scroll();
        self.dirty = true;
    }

    /// Index of the table-of-contents entry for what's at the top of the view.
    pub fn current_section(&self) -> Option<usize> {
        // The section whose heading is at or above the top of the view.
        let probe = self.scroll + 4.0;
        Document::section_at(&self.outline, |b| self.doc.top_of(b), probe).or_else(|| {
            // Above the first heading: count it if it's on screen.
            let first = self.outline.first()?;
            (self.doc.top_of(first.block) < self.scroll + self.view_height_units()).then_some(0)
        })
    }

    pub fn set_dark(&mut self, dark: bool) {
        let theme = if dark { Theme::DARK } else { Theme::LIGHT };
        if self.renderer.theme() != theme {
            self.renderer.set_theme(theme);
            self.dirty = true;
        }
    }

    pub fn scroll_by(&mut self, dy_logical: f32) {
        self.scroll += dy_logical / self.zoom;
        self.clamp_scroll();
        self.dirty = true;
    }

    /// Hit-test a point in the page area (logical px).
    pub fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        self.doc.hit(x / self.zoom, self.scroll + y / self.zoom)
    }

    // ---- gestures ----

    pub fn pointer_down(&mut self, x: f32, y: f32) {
        self.fling = 0.0;
        if self.pinch.is_some() {
            return;
        }
        self.drag = Some(Drag {
            start: (x, y),
            last_y: y,
            last_t: Instant::now(),
            moved: 0.0,
            velocity: 0.0,
        });
    }

    pub fn pointer_move(&mut self, x: f32, y: f32) {
        let Some(d) = &mut self.drag else { return };
        let dy = d.last_y - y;
        let now = Instant::now();
        let dt = now.duration_since(d.last_t).as_secs_f32().max(1e-3);
        d.velocity = 0.7 * d.velocity + 0.3 * (dy / dt);
        d.last_y = y;
        d.last_t = now;
        d.moved = d
            .moved
            .max(((x - d.start.0).powi(2) + (y - d.start.1).powi(2)).sqrt());
        if d.moved > TAP_SLOP {
            self.scroll_by(dy);
        }
    }

    /// Returns the hit if the press was a tap.
    pub fn pointer_up(&mut self, x: f32, y: f32) -> Option<Hit> {
        let d = self.drag.take()?;
        if x < 0.0 {
            return None; // cancelled
        }
        if d.moved <= TAP_SLOP {
            return self.hit(x, y);
        }
        if d.last_t.elapsed() < Duration::from_millis(80) {
            self.fling = d.velocity;
        }
        None
    }

    pub fn pinch_started(&mut self) {
        self.drag = None;
        self.fling = 0.0;
        self.pinch = Some(Pinch { zoom0: self.zoom });
    }

    pub fn pinch_updated(&mut self, scale: f32, _cx: f32, cy: f32) {
        if let Some(p) = &self.pinch {
            let z = p.zoom0 * scale;
            self.set_zoom(z, cy);
        }
    }

    pub fn pinch_ended(&mut self) {
        self.pinch = None;
    }

    /// Wheel / trackpad scroll. With Ctrl held, zoom like a browser.
    pub fn wheel(&mut self, dy: f32, y: f32, control: bool) {
        if control {
            self.set_zoom(self.zoom * (dy / 300.0).exp(), y);
        } else {
            self.scroll_by(-dy);
        }
    }

    /// Called every frame: fling, background re-breaking. Returns true if
    /// the page needs drawing.
    pub fn tick(&mut self, dt: f32) -> bool {
        if self.fling.abs() > 5.0 {
            self.scroll_by(self.fling * dt);
            self.fling *= (-dt * 3.0).exp();
            let max = (self.doc.total_height - self.view_height_units()).max(0.0);
            if self.scroll <= 0.0 || self.scroll >= max {
                self.fling = 0.0;
            }
        } else {
            self.fling = 0.0;
        }
        // While the fingers are down, leave the rest of the document alone;
        // afterwards, finish re-breaking it a few blocks per frame.
        if self.pinch.is_none() && self.doc.stale_blocks() > 0 {
            let shift = self.doc.catch_up(24, self.scroll);
            // Blocks above us changed height: move with them so the view
            // stays still.
            self.scroll += shift;
            self.clamp_scroll();
            self.dirty = true;
        }
        std::mem::take(&mut self.dirty)
    }

    /// Draw the page at physical resolution.
    pub fn draw(&mut self) -> SharedPixelBuffer<Rgba8Pixel> {
        let w = (self.view.0 * self.dpr).round().max(1.0) as u32;
        let h = (self.view.1 * self.dpr).round().max(1.0) as u32;
        if self.canvas.width() != w || self.canvas.height() != h {
            self.canvas = tiny_skia::Pixmap::new(w, h).unwrap();
        }
        let t = Instant::now();
        let vp = Viewport {
            scroll_y: self.scroll,
            px_per_unit: self.zoom * self.dpr,
            interactive: self.pinch.is_some(),
        };
        self.renderer.render(&self.doc, &mut self.canvas, vp);
        self.last_draw_ms = t.elapsed().as_secs_f64() * 1000.0;
        // The page is opaque, so premultiplied and straight RGBA agree.
        SharedPixelBuffer::clone_from_slice(self.canvas.data(), w, h)
    }

    pub fn status(&self) -> String {
        let pending = self.doc.stale_blocks();
        let mut s = format!(
            "relayout {:.2} ms · draw {:.1} ms · {} equations",
            self.last_relayout_ms,
            self.last_draw_ms,
            self.doc.equations.len()
        );
        if pending > 0 {
            s.push_str(&format!(" · {pending} blocks to re-break"));
        }
        s
    }
}

/// Wire a window to a reader. Returns the shared state (used by tests and
/// the headless screenshot mode).
pub fn connect(ui: &AppWindow, reader: Rc<RefCell<Reader>>) -> slint::Timer {
    let weak = ui.as_weak();
    let r = reader.clone();
    ui.on_pointer_down(move |x, y| r.borrow_mut().pointer_down(x, y));
    let r = reader.clone();
    ui.on_pointer_move(move |x, y| r.borrow_mut().pointer_move(x, y));
    let r = reader.clone();
    let w = weak.clone();
    ui.on_pointer_up(move |x, y| {
        let hit = r.borrow_mut().pointer_up(x, y);
        if let (Some(hit), Some(ui)) = (hit, w.upgrade()) {
            show_hit(&ui, &hit);
        }
    });
    let r = reader.clone();
    ui.on_wheel(move |_dx, dy, y, control| {
        r.borrow_mut().wheel(dy, y, control);
        true
    });
    let r = reader.clone();
    ui.on_pinch_started(move |_x, _y| r.borrow_mut().pinch_started());
    let r = reader.clone();
    ui.on_pinch_updated(move |scale, x, y| r.borrow_mut().pinch_updated(scale, x, y));
    let r = reader.clone();
    ui.on_pinch_ended(move || r.borrow_mut().pinch_ended());
    let r = reader.clone();
    ui.on_zoom_step(move |factor| {
        let mut r = r.borrow_mut();
        let anchor = r.view.1 / 2.0;
        let z = if factor == 0.0 { 1.0 } else { r.zoom * factor };
        r.set_zoom(z, anchor);
    });
    let r = reader.clone();
    let w = weak.clone();
    ui.on_toc_selected(move |i| {
        r.borrow_mut().jump_to_section(i as usize);
        if let Some(ui) = w.upgrade() {
            ui.set_toc_open(false);
        }
    });
    set_toc(ui, &reader.borrow());
    let w = weak.clone();
    ui.on_send_to_ai(move || {
        if let Some(ui) = w.upgrade() {
            let n = ui.get_context_text().chars().count();
            // Prototype: no AI service is called. This is where the request
            // would go, with the context as the first message.
            ui.set_panel_note(
                format!("Not connected to an AI yet. This would send {n} characters as context.")
                    .into(),
            );
        }
    });

    // One timer drives everything: size changes, fling, background
    // re-breaking, and redraws when something changed.
    let timer = slint::Timer::default();
    let mut last = Instant::now();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(16),
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let now = Instant::now();
            let dt = now.duration_since(last).as_secs_f32().min(0.1);
            last = now;
            tick_ui(&ui, &reader, dt);
        },
    );
    timer
}

/// One frame of UI work (public so the headless runner can drive it).
pub fn tick_ui(ui: &AppWindow, reader: &Rc<RefCell<Reader>>, dt: f32) {
    let mut r = reader.borrow_mut();
    let dpr = ui.window().scale_factor();
    r.resize((ui.get_page_width(), ui.get_page_height()), dpr);
    r.set_dark(ui.get_dark());
    if r.tick(dt) {
        let buf = r.draw();
        ui.set_page(slint::Image::from_rgba8(buf));
        ui.set_zoom_text(format!("{:.0}%", r.zoom * 100.0).into());
        ui.set_status_text(r.status().into());
        mark_current_section(ui, r.current_section());
    }
}

/// Fill the table of contents from the document's headings.
pub fn set_toc(ui: &AppWindow, r: &Reader) {
    let entries: Vec<TocEntry> = r
        .outline
        .iter()
        .map(|e| TocEntry {
            title: e.title.clone().into(),
            level: e.level as i32,
            current: false,
        })
        .collect();
    ui.set_toc(ModelRc::new(VecModel::from(entries)));
}

/// Highlight the section being read; touches only rows that change.
fn mark_current_section(ui: &AppWindow, current: Option<usize>) {
    let model = ui.get_toc();
    for i in 0..model.row_count() {
        if let Some(mut e) = model.row_data(i) {
            let is = Some(i) == current;
            if e.current != is {
                e.current = is;
                model.set_row_data(i, e);
            }
        }
    }
}

fn show_hit(ui: &AppWindow, hit: &Hit) {
    ui.set_context_text(hit.context().into());
    let note = match &hit.kind {
        HitKind::Equation { display: true, .. } => "Tapped a display equation.",
        HitKind::Equation { .. } => "Tapped an inline equation.",
        HitKind::Text { .. } => "Tapped text: the whole paragraph's Markdown is the context.",
    };
    ui.set_panel_note(note.into());
    ui.set_panel_open(true);
}

/// Run the app on the current platform with a Markdown document.
pub fn run(source: String, title: &str) -> Result<(), slint::PlatformError> {
    let ui = AppWindow::new()?;
    ui.set_doc_title(title.into());
    let size = ui.window().size().to_logical(ui.window().scale_factor());
    let reader = Rc::new(RefCell::new(Reader::new(
        source,
        (size.width, size.height),
        ui.window().scale_factor(),
    )));
    let _timer = connect(&ui, reader);
    ui.run()
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: slint::android::AndroidApp) {
    slint::android::init(app).expect("Slint Android backend");
    run(SAMPLE.to_string(), "Algebraic topology (sample)").expect("app");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinch_keeps_the_anchor_line_in_place_and_tap_finds_source() {
        let mut r = Reader::new(SAMPLE.to_string(), (400.0, 700.0), 2.0);
        r.scroll = r.doc.top_of(10);
        let anchor = 300.0;
        let before = r.scroll + anchor / r.zoom;
        let block = r.doc.block_at(before);
        r.pinch_started();
        for k in 1..=20 {
            r.pinch_updated(1.0 + k as f32 * 0.05, 200.0, anchor);
        }
        r.pinch_ended();
        assert!((r.zoom - 2.0).abs() < 1e-3);
        // Same block under the fingers.
        assert_eq!(r.doc.block_at(r.scroll + anchor / r.zoom), block);
        // Draining the background work doesn't move the view off that block.
        while r.doc.stale_blocks() > 0 {
            r.tick(0.016);
        }
        assert_eq!(r.doc.block_at(r.scroll + anchor / r.zoom), block);

        // A tap with no movement is a tap.
        r.scroll = 0.0;
        r.pointer_down(30.0, 30.0);
        let hit = r.pointer_up(30.0, 30.0).expect("tap hits the heading");
        assert!(hit.block_markdown.starts_with("# Chapter 3"));
    }

    #[test]
    fn table_of_contents_lists_every_level_and_jumps() {
        let mut r = Reader::new(SAMPLE.to_string(), (400.0, 700.0), 2.0);
        // Two chapters, with sections, subsections and subsubsections.
        let levels: Vec<u8> = r.outline.iter().map(|e| e.level).collect();
        assert_eq!(levels.iter().filter(|&&l| l == 1).count(), 2);
        for l in 2..=4 {
            assert!(levels.contains(&l), "no level-{l} heading");
        }
        let ch4 = r
            .outline
            .iter()
            .position(|e| e.title.starts_with("Chapter 4"))
            .unwrap();
        // Zoom first, so far-away positions are estimates, then jump.
        r.set_zoom(1.7, 300.0);
        assert!(r.doc.stale_blocks() > 0);
        r.jump_to_section(ch4);
        assert_eq!(r.doc.stale_blocks(), 0);
        assert_eq!(r.doc.top_of(r.outline[ch4].block), r.scroll);
        assert_eq!(r.current_section(), Some(ch4));
        // A subsubsection near the end.
        let last = r.outline.len() - 2;
        r.jump_to_section(last);
        assert!(r.current_section().unwrap() >= last);
    }

    #[test]
    fn drag_scrolls_and_is_not_a_tap() {
        let mut r = Reader::new(SAMPLE.to_string(), (400.0, 700.0), 2.0);
        r.pointer_down(100.0, 400.0);
        for y in (100..400).rev().step_by(20) {
            r.pointer_move(100.0, y as f32);
        }
        assert!(r.pointer_up(100.0, 100.0).is_none());
        assert!(r.scroll > 200.0);
    }
}
