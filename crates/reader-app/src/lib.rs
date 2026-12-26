//! The reader app: Slint chrome around a reading view drawn by reader-core.
//!
//! Runs on Android (NativeActivity, no Java or Kotlin of our own) and on the
//! desktop (winit). The same code handles both; only the entry point differs.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;
// std's Instant panics in the browser; web-time is std's on other platforms.
use web_time::Instant;

use reader_core::layout::PAGE_PADDING;
use reader_core::{Document, Engine, Hit, HitKind, OutlineEntry, Renderer, Theme, Viewport};
use slint::{ComponentHandle, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};

slint::include_modules!();

pub mod files;
#[cfg(target_os = "android")]
mod platform;
#[cfg(target_arch = "wasm32")]
mod web;

use std::path::PathBuf;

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
/// Holding this long without moving starts selecting blocks.
pub const LONG_PRESS: Duration = Duration::from_millis(450);
/// While selecting, a finger this close to the top or bottom edge scrolls.
const EDGE: f32 = 48.0;

struct Drag {
    start: (f32, f32),
    down_at: Instant,
    last: (f32, f32),
    last_t: Instant,
    moved: f32,
    velocity: f32,
    /// A long press turned this drag into a selection.
    selecting: bool,
    /// The drag scrolls a wide display equation sideways: (block, its
    /// scroll when the drag started).
    pan: Option<(usize, f32)>,
    /// Direction decided once the finger moved past the tap slop.
    decided: bool,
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
    /// Sideways scroll of wide display equations (block -> layout units).
    pans: std::collections::HashMap<usize, f32>,
    /// Selected blocks, sorted.
    selection: Vec<usize>,
    /// Selection before the current long-press drag, and where it started.
    sel_base: Vec<usize>,
    sel_anchor: usize,
    /// Bumped whenever the selection changes, so the UI knows to update.
    pub selection_version: u64,
    dirty: bool,
    /// What the contents list's pictures were last drawn for (theme, scale, width).
    toc_key: Option<(bool, u32, u32)>,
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
            pans: std::collections::HashMap::new(),
            selection: Vec::new(),
            sel_base: Vec::new(),
            sel_anchor: 0,
            selection_version: 0,
            dirty: true,
            toc_key: None,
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
        self.toc_key = None;
        self.pans.clear();
        self.renderer.clear_pans();
        self.clear_selection();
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

    /// Pictures of the table of contents entries, typeset like the page
    /// (so math in headings is real math): one per outline entry, as
    /// (pixels, logical width, logical height), or None if a title didn't
    /// come out as one line of text.
    pub fn toc_pictures(
        &mut self,
        dpr: f32,
        list_width: f32,
    ) -> Option<Vec<(SharedPixelBuffer<Rgba8Pixel>, f32, f32)>> {
        // Titles as Markdown paragraphs: chapters and sections bold.
        let titles: Vec<String> = self
            .outline
            .iter()
            .map(|e| {
                let t = self.doc.heading_markdown(e.block);
                // Keep "- x", "> x", "1. x" from turning into lists or quotes.
                let t = match t.chars().next() {
                    Some(c) if "-+*>#|=".contains(c) => format!("\\{t}"),
                    _ => t,
                };
                let t = escape_list_number(&t);
                if e.level <= 2 { format!("**{t}**") } else { t }
            })
            .collect();
        let mut out: Vec<Option<(SharedPixelBuffer<Rgba8Pixel>, f32, f32)>> =
            vec![None; self.outline.len()];
        let base = self.renderer.theme();
        let mut renderer = Renderer::new();
        // One small document per heading level (they share a font size and
        // an indent, so a line width): one Typst compile each.
        let mut levels: Vec<u8> = self.outline.iter().map(|e| e.level).collect();
        levels.sort_unstable();
        levels.dedup();
        for level in levels {
            let idx: Vec<usize> = (0..self.outline.len())
                .filter(|&i| self.outline[i].level == level)
                .collect();
            let size = match level {
                1 => 16.0,
                2 => 15.0,
                3 => 14.0,
                _ => 13.0,
            };
            let unit = size / 16.0; // logical px per layout unit
            let avail = (list_width - toc_text_x(level) - 20.0).max(60.0);
            let src: Vec<&str> = idx.iter().map(|&i| titles[i].as_str()).collect();
            let mini = Document::new(&mut self.engine, src.join("\n\n"), avail / unit);
            if mini.blocks.len() != idx.len() {
                return None;
            }
            let mut theme = base;
            theme.background = [0, 0, 0, 0];
            if level >= 4 {
                theme.text = base.marker;
            }
            renderer.set_theme(theme);
            for (k, &i) in idx.iter().enumerate() {
                let b = &mini.blocks[k];
                let width = b.layout.as_ref().map(|l| l.width()).unwrap_or(0.0);
                let (ox, oy) = mini.content_origin(k);
                let s = unit * dpr;
                let w = ((ox + width + 2.0) * s).ceil().max(1.0) as u32;
                let h = ((b.height + 4.0) * s).ceil().max(1.0) as u32;
                let mut canvas = tiny_skia::Pixmap::new(w, h)?;
                let vp = Viewport { scroll_y: oy - 2.0, px_per_unit: s, interactive: false };
                renderer.render(&mini, &mut canvas, vp);
                let x0 = ((ox - 1.0) * s).floor().clamp(0.0, w as f32 - 1.0) as u32;
                let crop = canvas.clone_rect(tiny_skia::IntRect::from_xywh(x0 as i32, 0, w - x0, h)?)?;
                // Slint wants straight alpha; tiny-skia keeps premultiplied.
                let mut px = crop.data().to_vec();
                for p in px.chunks_exact_mut(4) {
                    let a = p[3] as u32;
                    if a > 0 && a < 255 {
                        for c in &mut p[..3] {
                            *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
                        }
                    }
                }
                let buf = SharedPixelBuffer::clone_from_slice(&px, crop.width(), crop.height());
                out[i] = Some((buf, crop.width() as f32 / dpr, crop.height() as f32 / dpr));
            }
        }
        out.into_iter().collect()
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
        let now = Instant::now();
        self.drag = Some(Drag {
            start: (x, y),
            down_at: now,
            last: (x, y),
            last_t: now,
            moved: 0.0,
            velocity: 0.0,
            selecting: false,
            pan: None,
            decided: false,
        });
    }

    /// The wide display equation under page point y, if any: (block, how
    /// far it can scroll sideways).
    fn wide_equation_at(&self, y: f32) -> Option<(usize, f32)> {
        let doc_y = self.scroll + y / self.zoom;
        if doc_y < 0.0 || doc_y > self.doc.total_height {
            return None;
        }
        let b = self.doc.block_at(doc_y);
        let over = self.doc.display_overflow(b);
        (over > 0.0).then_some((b, over))
    }

    /// Scroll a wide display equation sideways (layout units).
    pub fn set_pan(&mut self, block: usize, pan: f32) {
        let over = self.doc.display_overflow(block);
        let pan = pan.clamp(0.0, over);
        self.pans.insert(block, pan);
        self.renderer.set_pan(block, pan);
        self.dirty = true;
    }

    pub fn pan_of(&self, block: usize) -> f32 {
        self.pans.get(&block).copied().unwrap_or(0.0).min(self.doc.display_overflow(block))
    }

    pub fn pointer_move(&mut self, x: f32, y: f32) {
        let Some(d) = &mut self.drag else { return };
        let dy = d.last.1 - y;
        let now = Instant::now();
        let dt = now.duration_since(d.last_t).as_secs_f32().max(1e-3);
        d.velocity = 0.7 * d.velocity + 0.3 * (dy / dt);
        d.last = (x, y);
        d.last_t = now;
        d.moved = d
            .moved
            .max(((x - d.start.0).powi(2) + (y - d.start.1).powi(2)).sqrt());
        if d.selecting {
            self.extend_selection_to(y);
            return;
        }
        if d.moved > TAP_SLOP && !d.decided {
            // Mostly sideways, starting on an equation wider than the
            // column: this drag scrolls that equation instead of the page.
            d.decided = true;
            let (sx, sy) = d.start;
            if (x - sx).abs() > (y - sy).abs() {
                let start = sy;
                if let Some((b, _)) = self.wide_equation_at(start) {
                    let p = self.pan_of(b);
                    if let Some(d) = &mut self.drag {
                        d.pan = Some((b, p));
                    }
                }
            }
        }
        let Some(d) = &self.drag else { return };
        if let Some((b, p0)) = d.pan {
            let dx = d.start.0 - x;
            self.set_pan(b, p0 + dx / self.zoom);
        } else if d.moved > TAP_SLOP {
            self.scroll_by(dy);
        }
    }

    /// Returns the hit if the press was a tap (and nothing is selected; with
    /// a selection, a tap adds or removes that block instead).
    pub fn pointer_up(&mut self, x: f32, y: f32) -> Option<Hit> {
        let d = self.drag.take()?;
        if x < 0.0 || d.selecting {
            return None; // cancelled, or the end of a selection drag
        }
        if d.moved <= TAP_SLOP {
            let hit = self.hit(x, y)?;
            if self.selection.is_empty() {
                return Some(hit);
            }
            self.toggle_block(hit.block);
            return None;
        }
        if d.pan.is_none() && d.last_t.elapsed() < Duration::from_millis(80) {
            self.fling = d.velocity;
        }
        None
    }

    /// Start selecting if the finger has been held still long enough.
    /// Called every frame with the current time; returns true if it started.
    pub fn check_long_press(&mut self, now: Instant) -> bool {
        let Some(d) = &self.drag else { return false };
        if d.selecting || d.moved > TAP_SLOP || now.duration_since(d.down_at) < LONG_PRESS {
            return false;
        }
        let (x, y) = d.start;
        let Some(hit) = self.hit(x, y) else { return false };
        if let Some(d) = &mut self.drag {
            d.selecting = true;
        }
        self.sel_base = self.selection.clone();
        self.sel_anchor = hit.block;
        self.extend_selection_to(y);
        true
    }

    /// During a selection drag: select from the anchor block to the block
    /// under `y` (logical px in the page), on top of what was selected before.
    fn extend_selection_to(&mut self, y: f32) {
        let doc_y = (self.scroll + y.max(0.0) / self.zoom).min(self.doc.total_height);
        let cur = self.doc.block_at(doc_y);
        let (lo, hi) = (self.sel_anchor.min(cur), self.sel_anchor.max(cur));
        let mut sel = self.sel_base.clone();
        sel.extend(lo..=hi);
        sel.sort_unstable();
        sel.dedup();
        self.set_selection(sel);
    }

    fn toggle_block(&mut self, block: usize) {
        let mut sel = self.selection.clone();
        match sel.binary_search(&block) {
            Ok(i) => {
                sel.remove(i);
            }
            Err(i) => sel.insert(i, block),
        }
        self.set_selection(sel);
    }

    fn set_selection(&mut self, sel: Vec<usize>) {
        if sel != self.selection {
            self.selection = sel;
            self.renderer.set_selection(&self.selection);
            self.selection_version += 1;
            self.dirty = true;
        }
    }

    pub fn clear_selection(&mut self) {
        self.set_selection(Vec::new());
        if let Some(d) = &mut self.drag {
            d.selecting = false;
        }
    }

    pub fn selection(&self) -> &[usize] {
        &self.selection
    }

    /// The Markdown source of the selected blocks, ready to paste.
    pub fn selection_markdown(&self) -> String {
        self.doc.blocks_markdown(&self.selection)
    }

    pub fn pinch_started(&mut self) {
        if let Some(d) = &self.drag
            && d.selecting
        {
            return; // a second finger mid-selection: ignore it
        }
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
        self.wheel2d(0.0, dy, y, control)
    }

    /// Wheel with a sideways part (trackpads, Shift+wheel): over a wide
    /// display equation, sideways scrolling moves the equation.
    pub fn wheel2d(&mut self, dx: f32, dy: f32, y: f32, control: bool) {
        if !control && dx.abs() > dy.abs() {
            if let Some((b, _)) = self.wide_equation_at(y) {
                let p = self.pan_of(b);
                self.set_pan(b, p - dx / self.zoom);
            }
            return;
        }
        if control {
            self.set_zoom(self.zoom * (dy / 300.0).exp(), y);
        } else {
            self.scroll_by(-dy);
        }
    }

    /// Called every frame: fling, background re-breaking. Returns true if
    /// the page needs drawing.
    pub fn tick(&mut self, dt: f32) -> bool {
        self.check_long_press(Instant::now());
        // Selecting near an edge scrolls the page, carrying the selection.
        if let Some(d) = &self.drag
            && d.selecting
        {
            let y = d.last.1;
            let speed = if y < EDGE {
                -(EDGE - y) * 20.0
            } else if y > self.view.1 - EDGE {
                (y - (self.view.1 - EDGE)) * 20.0
            } else {
                0.0
            };
            if speed != 0.0 {
                self.scroll_by(speed * dt);
                self.extend_selection_to(y);
            }
        }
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

/// What the file menu is showing.
struct FileMenu {
    dir: PathBuf,
    /// Rows as shown: (kind as in FileEntry, path).
    rows: Vec<(i32, PathBuf)>,
    /// Waiting for the user to allow file access in Settings.
    waiting_for_access: bool,
    since_check: f32,
}

pub const SAMPLE_TITLE: &str = "Algebraic topology (sample)";

/// The document to open at start: the file opened last, or the sample.
pub fn initial_document() -> (String, String) {
    files::last_file()
        .and_then(|p| files::read(&p).ok())
        .unwrap_or_else(|| (SAMPLE.to_string(), SAMPLE_TITLE.into()))
}

fn has_file_access() -> bool {
    #[cfg(target_os = "android")]
    {
        platform::has_file_access()
    }
    #[cfg(not(target_os = "android"))]
    {
        true
    }
}

fn refresh_file_menu(ui: &AppWindow, m: &mut FileMenu) {
    m.rows.clear();
    let mut entries: Vec<FileEntry> = Vec::new();
    let mut push = |rows: &mut Vec<(i32, PathBuf)>, kind: i32, name: String, path: PathBuf| {
        entries.push(FileEntry { name: name.into(), kind });
        rows.push((kind, path));
    };
    push(&mut m.rows, 3, SAMPLE_TITLE.into(), PathBuf::new());
    #[cfg(target_arch = "wasm32")]
    {
        // The browser has no folders to browse: offer its file picker.
        push(&mut m.rows, 4, "Open a Markdown file from this device".into(), PathBuf::new());
        ui.set_files_folder("Files stay in your browser; nothing is uploaded.".into());
        ui.set_files_need_access(false);
        ui.set_files_note("".into());
        m.waiting_for_access = false;
        ui.set_files(ModelRc::new(VecModel::from(entries)));
        return;
    }
    #[allow(unreachable_code)]
    ui.set_files_folder(m.dir.to_string_lossy().into_owned().into());
    m.waiting_for_access = !has_file_access();
    if m.waiting_for_access {
        ui.set_files_need_access(true);
        ui.set_files_note(
            "To open your own Markdown files, allow TeX Reader to read files on this device. \
             Android lists this as \"All files access\". The app only reads files you open here."
                .into(),
        );
    } else {
        ui.set_files_need_access(false);
        let at_home = cfg!(target_os = "android") && m.dir == files::home_dir();
        if let Some(parent) = m.dir.parent().filter(|_| !at_home) {
            push(&mut m.rows, 2, "Up one folder".into(), parent.to_path_buf());
        }
        match files::list(&m.dir) {
            Ok(list) => {
                let empty = if list.is_empty() { "No folders or Markdown files here." } else { "" };
                ui.set_files_note(empty.into());
                for e in list {
                    push(&mut m.rows, if e.is_dir { 1 } else { 0 }, e.name, e.path);
                }
            }
            Err(e) => ui.set_files_note(format!("Can't read this folder: {e}").into()),
        }
    }
    log::info!(
        "file menu {} access={} rows={}",
        m.dir.display(),
        !m.waiting_for_access,
        entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>().join("|")
    );
    ui.set_files(ModelRc::new(VecModel::from(entries)));
}

/// Open a document in the reader and update the chrome to match.
fn show_document(ui: &AppWindow, reader: &Rc<RefCell<Reader>>, text: String, title: &str) {
    let mut r = reader.borrow_mut();
    r.open(text);
    ui.set_doc_title(title.into());
    ui.set_panel_open(false);
    log::info!("opened {title}: {} blocks, {} equations", r.doc.blocks.len(), r.doc.equations.len());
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
    ui.on_wheel(move |dx, dy, y, control| {
        r.borrow_mut().wheel2d(dx, dy, y, control);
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

    let menu = Rc::new(RefCell::new(FileMenu {
        dir: files::last_file()
            .and_then(|p| p.parent().map(PathBuf::from))
            .unwrap_or_else(files::home_dir),
        rows: Vec::new(),
        waiting_for_access: false,
        since_check: 0.0,
    }));
    let m = menu.clone();
    let w = weak.clone();
    ui.on_open_files(move || {
        if let Some(ui) = w.upgrade() {
            refresh_file_menu(&ui, &mut m.borrow_mut());
            ui.set_files_open(true);
        }
    });
    let m = menu.clone();
    let w = weak.clone();
    let r = reader.clone();
    ui.on_file_selected(move |i| {
        let Some(ui) = w.upgrade() else { return };
        let mut m = m.borrow_mut();
        let Some((kind, path)) = m.rows.get(i as usize).cloned() else { return };
        match kind {
            1 | 2 => {
                m.dir = path;
                refresh_file_menu(&ui, &mut m);
            }
            3 => {
                show_document(&ui, &r, SAMPLE.to_string(), SAMPLE_TITLE);
                ui.set_files_open(false);
            }
            4 => {
                #[cfg(target_arch = "wasm32")]
                web::pick_file();
            }
            _ => match files::read(&path) {
                Ok((text, title)) => {
                    show_document(&ui, &r, text, &title);
                    files::remember_last_file(&path);
                    ui.set_files_open(false);
                }
                Err(e) => ui.set_files_note(format!("Can't open {}: {e}", path.display()).into()),
            },
        }
    });
    ui.on_copied(move |_text| {
        #[cfg(target_arch = "wasm32")]
        web::copy_to_clipboard(&_text);
    });
    #[cfg(target_arch = "wasm32")]
    {
        // The browser's file picker hands the chosen file back here.
        let w = weak.clone();
        let r = reader.clone();
        web::on_file_opened(move |name, text| {
            if let Some(ui) = w.upgrade() {
                let title = std::path::Path::new(&name)
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or(name);
                show_document(&ui, &r, text, &title);
                ui.set_files_open(false);
            }
        });
    }
    ui.on_request_file_access(move || {
        #[cfg(target_os = "android")]
        platform::request_file_access();
    });
    let r = reader.clone();
    ui.on_clear_selection(move || r.borrow_mut().clear_selection());
    let r = reader.clone();
    let w = weak.clone();
    ui.on_show_selection_source(move || {
        let Some(ui) = w.upgrade() else { return };
        let r = r.borrow();
        let n = r.selection().len();
        ui.set_context_text(r.selection_markdown().into());
        ui.set_panel_note(
            format!("The Markdown of {n} selected block{}.", if n == 1 { "" } else { "s" }).into(),
        );
        ui.set_panel_open(true);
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
            // Back from Settings with access allowed: show the files.
            let mut m = menu.borrow_mut();
            if ui.get_files_open() && m.waiting_for_access {
                m.since_check += dt;
                if m.since_check > 1.0 {
                    m.since_check = 0.0;
                    if has_file_access() {
                        refresh_file_menu(&ui, &mut m);
                    }
                }
            }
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
    let key = Some((ui.get_dark(), (dpr * 100.0).round() as u32, toc_width(ui).round() as u32));
    if r.toc_key != key {
        set_toc(ui, &mut r);
    }
    let version = r.selection_version;
    let redraw = r.tick(dt);
    if r.selection_version != version || ui.get_selection_count() as usize != r.selection().len() {
        ui.set_selection_count(r.selection().len() as i32);
        ui.set_selection_text(r.selection_markdown().into());
        ui.set_selection_note("".into());
    }
    if redraw {
        let buf = r.draw();
        ui.set_page(slint::Image::from_rgba8(buf));
        ui.set_zoom_text(format!("{:.0}%", r.zoom * 100.0).into());
        ui.set_status_text(r.status().into());
        mark_current_section(ui, r.current_section());
    }
}

/// Where a contents entry's text starts (logical px), as in app.slint.
fn toc_text_x(level: u8) -> f32 {
    16.0 + (level as f32 - 1.0) * 18.0 + if level > 1 { 14.0 } else { 0.0 }
}

/// Width of the contents list (logical px), as in app.slint.
fn toc_width(ui: &AppWindow) -> f32 {
    let w = ui.get_page_width();
    if ui.get_toc_fullscreen() { w } else { w.min(330.0).min(w * 0.86) }
}

/// "1. Intro" or "2) Intro" would start a list: escape the dot.
fn escape_list_number(t: &str) -> String {
    let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
    match t[digits..].chars().next() {
        Some(c @ ('.' | ')')) if digits > 0 && t[digits + 1..].starts_with(' ') => {
            format!("{}\\{c}{}", &t[..digits], &t[digits + 1..])
        }
        _ => t.to_string(),
    }
}

/// Fill the table of contents from the document's headings, with each
/// title typeset like the page (math included). Plain text if that fails.
pub fn set_toc(ui: &AppWindow, r: &mut Reader) {
    let dpr = ui.window().scale_factor();
    let width = toc_width(ui);
    let pictures = r.toc_pictures(dpr, width);
    let current = r.current_section();
    let entries: Vec<TocEntry> = r
        .outline
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let (art, w, h) = match pictures.as_ref().and_then(|p| p.get(i)) {
                Some((buf, w, h)) => (slint::Image::from_rgba8(buf.clone()), *w, *h),
                None => (slint::Image::default(), 0.0, 0.0),
            };
            TocEntry {
                title: e.title.clone().into(),
                level: e.level as i32,
                current: Some(i) == current,
                art,
                art_width: w,
                art_height: h,
            }
        })
        .collect();
    ui.set_toc(ModelRc::new(VecModel::from(entries)));
    r.toc_key = Some((r.renderer.theme().dark, (dpr * 100.0).round() as u32, width.round() as u32));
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
    // Plain source, ready to paste: the equation's LaTeX with its
    // delimiters, or the whole block's Markdown.
    let (text, note) = match &hit.kind {
        HitKind::Equation { latex, display: true, .. } => (
            format!("$${latex}$$"),
            "A display equation. Long-press to select whole blocks.",
        ),
        HitKind::Equation { latex, .. } => (
            format!("${latex}$"),
            "An inline equation. Long-press to select whole blocks.",
        ),
        HitKind::Text { .. } => (
            hit.block_markdown.clone(),
            "This block's Markdown. Long-press to select several blocks.",
        ),
    };
    ui.set_context_text(text.into());
    ui.set_panel_note(note.into());
    ui.set_panel_open(true);
}

/// Run the app on the current platform with a Markdown document.
pub fn run(source: String, title: &str) -> Result<(), slint::PlatformError> {
    let ui = AppWindow::new()?;
    ui.set_doc_title(title.into());
    #[cfg(target_arch = "wasm32")]
    ui.set_use_safe_area(false);
    let size = ui.window().size().to_logical(ui.window().scale_factor());
    let reader = Rc::new(RefCell::new(Reader::new(
        source,
        (size.width, size.height),
        ui.window().scale_factor(),
    )));
    #[cfg(target_arch = "wasm32")]
    {
        // For the page's self-check: once laid out, report whether every
        // display equation is at full size (as tall as typeset).
        let r = reader.clone();
        slint::Timer::single_shot(Duration::from_millis(3000), move || {
            let r = r.borrow();
            let d = &r.doc;
            let (mut n, mut bad) = (0, 0);
            for b in &d.blocks {
                if let reader_core::markdown::BlockKind::DisplayMath(id) = b.kind
                    && let Ok(eq) = &d.equations[id].typeset
                {
                    n += 1;
                    if b.fit_scale != 1.0 || (b.height - eq.height).abs() > 1e-3 {
                        bad += 1;
                    }
                }
            }
            web::console_log(&format!(
                "display math: {n} equations, {bad} not at full size (zoom {:.2}, column {:.0})",
                r.zoom, d.width
            ));
        });
    }
    let timer = connect(&ui, reader);
    #[cfg(target_arch = "wasm32")]
    {
        let w = ui.as_weak();
        web::on_resize(move |width, height| {
            if let Some(ui) = w.upgrade() {
                ui.window().set_size(slint::LogicalSize::new(width, height));
                let s = ui.window().size();
                web::console_log(&format!(
                    "window {width}x{height} css px = {}x{} device px at scale {}",
                    s.width,
                    s.height,
                    ui.window().scale_factor()
                ));
            }
        });
        // In the browser run() returns at once and the page keeps running:
        // keep the window and its timer alive.
        let r = ui.run();
        std::mem::forget(timer);
        std::mem::forget(ui);
        return r;
    }
    #[allow(unreachable_code)]
    {
        let r = ui.run();
        drop(timer);
        r
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: slint::android::AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("texreader"),
    );
    platform::init(&app);
    slint::android::init(app).expect("Slint Android backend");
    let (text, title) = initial_document();
    log::info!("starting with {title}");
    run(text, &title).expect("app");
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
    fn long_press_selects_blocks_and_copies_their_markdown() {
        let mut r = Reader::new(SAMPLE.to_string(), (400.0, 700.0), 2.0);
        // Hold on the chapter heading: nothing happens before the delay.
        r.pointer_down(30.0, 30.0);
        assert!(!r.check_long_press(Instant::now()));
        assert!(r.check_long_press(Instant::now() + LONG_PRESS * 2));
        assert_eq!(r.selection(), &[0]);
        // Drag down: every block in between is selected.
        r.pointer_move(30.0, 200.0);
        r.pointer_move(30.0, 400.0);
        assert!(r.pointer_up(30.0, 400.0).is_none(), "ending a selection is not a tap");
        let last = r.doc.block_at(400.0);
        assert_eq!(r.selection(), (0..=last).collect::<Vec<_>>().as_slice());
        // Neighbouring blocks copy as one stretch of the source file.
        let md = r.selection_markdown();
        assert!(md.starts_with("# Chapter 3"));
        let end = r.doc.blocks[last].src.end;
        assert_eq!(md, r.doc.source[r.doc.blocks[0].src.start..end].trim());
        // With a selection, a tap toggles a block instead of opening the panel.
        r.pointer_down(30.0, 30.0);
        assert!(r.pointer_up(30.0, 30.0).is_none());
        assert!(!r.selection().contains(&0));
        let far = r.doc.blocks.len() - 1;
        r.toggle_block(far);
        let md = r.selection_markdown();
        assert!(md.ends_with(r.doc.source[r.doc.blocks[far].src.clone()].trim()));
        r.clear_selection();
        assert!(r.selection().is_empty());
        r.pointer_down(30.0, 30.0);
        assert!(r.pointer_up(30.0, 30.0).is_some(), "taps open the panel again");
    }

    #[test]
    fn contents_entries_are_typeset_with_their_math() {
        let mut r = Reader::new(SAMPLE.to_string(), (400.0, 700.0), 2.0);
        let i = r.outline.iter().position(|e| e.title.starts_with("The pair")).unwrap();
        assert_eq!(r.doc.heading_markdown(r.outline[i].block), "The pair $(D^n, S^{n-1})$");
        let pics = r.toc_pictures(2.0, 330.0).expect("every title typeset");
        assert_eq!(pics.len(), r.outline.len());
        // A long title wraps to two lines in a narrow list.
        let long = r.outline.iter().position(|e| e.title.starts_with("Projective space")).unwrap();
        let one_line = pics[i].2;
        assert!(pics[long].2 > one_line * 1.5, "{} vs {}", pics[long].2, one_line);
        assert!(pics.iter().all(|p| p.1 <= 330.0));
        assert_eq!(escape_list_number("1. Intro"), "1\\. Intro");
    }

    #[test]
    fn display_math_grows_with_the_zoom_and_scrolls_sideways_when_wide() {
        let mut r = Reader::new(SAMPLE.to_string(), (400.0, 700.0), 2.0);
        let d = &r.doc;
        let eq_blocks: Vec<usize> = (0..d.blocks.len())
            .filter(|&i| matches!(d.blocks[i].kind, reader_core::markdown::BlockKind::DisplayMath(_)))
            .collect();
        let heights: Vec<f32> = eq_blocks.iter().map(|&i| d.blocks[i].height).collect();
        r.set_zoom(2.5, 300.0);
        r.doc.settle();
        // In layout units a display equation's height never changes, so on
        // screen it grows exactly with the zoom, like the text.
        for (k, &i) in eq_blocks.iter().enumerate() {
            assert_eq!(r.doc.blocks[i].height, heights[k]);
        }
        // At 250% some equations are wider than the column and scroll sideways.
        let wide = *eq_blocks.iter().find(|&&i| r.doc.display_overflow(i) > 0.0).expect("a wide equation");
        r.scroll = r.doc.top_of(wide);
        let y = (r.doc.content_origin(wide).1 + 2.0 - r.scroll) * r.zoom;
        r.pointer_down(300.0, y);
        for k in 1..=10 {
            r.pointer_move(300.0 - 20.0 * k as f32, y + 1.0);
        }
        assert!(r.pointer_up(100.0, y + 1.0).is_none());
        let over = r.doc.display_overflow(wide);
        assert!((r.pan_of(wide) - (200.0 / r.zoom).min(over)).abs() < 1e-3);
        assert_eq!(r.scroll, r.doc.top_of(wide), "a sideways drag doesn't scroll the page");
        r.wheel2d(-1000.0, 0.0, y, false);
        assert_eq!(r.pan_of(wide), over);
    }

    #[test]
    fn display_math_is_full_size_after_starting_in_a_tiny_window() {
        // In the browser the window has no size yet when the reader is made,
        // and gets its real size a moment later. Display equations must
        // still come out at full size, matching the text.
        let mut r = Reader::new(SAMPLE.to_string(), (1.0, 1.0), 1.0);
        r.resize((1450.0, 380.0), 1.31);
        for _ in 0..200 {
            r.tick(0.016);
        }
        let d = &r.doc;
        for (i, b) in d.blocks.iter().enumerate() {
            if let reader_core::markdown::BlockKind::DisplayMath(id) = b.kind {
                let eq = d.equations[id].typeset.as_ref().unwrap();
                assert_eq!(b.fit_scale, 1.0, "block {i}");
                assert!((b.height - eq.height).abs() < 1e-3, "block {i}: {} vs {}", b.height, eq.height);
            }
        }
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
