//! Draws the visible part of a `Document` into a pixel buffer with
//! tiny-skia. Only what is on screen is drawn, at the current zoom.
//!
//! Glyph outlines are cached in font units, so a zoom only changes the
//! transform they are filled with. Equations are rasterised from their
//! Typst frames at the current scale and cached until the scale changes.

use std::collections::HashMap;

use parley::PositionedLayoutItem;
use tiny_skia::{Color, FillRule, Paint, Path, PathBuilder, Pixmap, PixmapPaint, Rect, Transform};
use typst::utils::Scalar;

use crate::layout::{Block, Brush, Document, PAGE_PADDING};
use crate::markdown::BlockKind;
use crate::theme::{Theme, recolor_math};

const CODE_PADDING: f32 = 8.0;

#[derive(Default)]
pub struct Renderer {
    glyphs: HashMap<(u64, u32, u32), Option<Path>>,
    /// Rasterised glyphs: offset from the pen position and the bitmap.
    bitmaps: HashMap<GlyphKey, Option<(i32, i32, Pixmap)>>,
    upem: HashMap<(u64, u32), f32>,
    /// Equation id -> (pixels per unit it was drawn at, raster, last frame used).
    eq_cache: HashMap<usize, (f32, Pixmap, u64)>,
    frame: u64,
    theme: Theme,
    selection: Vec<usize>,
    /// Sideways scroll of wide display equations: block -> layout units.
    pans: HashMap<usize, f32>,
    pub stats: FrameStats,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FrameStats {
    pub blocks_drawn: usize,
    pub glyphs_drawn: usize,
    pub equations_rasterised: usize,
    pub equations_drawn: usize,
}

/// What part of the document to draw.
#[derive(Clone, Copy, Debug)]
pub struct Viewport {
    /// Document y (layout units) at the top of the canvas.
    pub scroll_y: f32,
    /// Screen pixels per layout unit (zoom × device pixel ratio).
    pub px_per_unit: f32,
    /// True while a pinch is in progress: equations already rasterised at
    /// another scale are stretched instead of re-rendered (slightly soft for
    /// a moment, like a browser mid-pinch). Text is always drawn sharp.
    pub interactive: bool,
}

impl Renderer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn theme(&self) -> Theme {
        self.theme
    }

    /// Switch colours. Layouts are untouched; only cached equation bitmaps
    /// are redrawn (glyph bitmaps are keyed by colour already).
    /// How far a wide display equation is scrolled sideways (layout units).
    pub fn set_pan(&mut self, block: usize, pan: f32) {
        if pan > 0.0 {
            self.pans.insert(block, pan);
        } else {
            self.pans.remove(&block);
        }
    }

    pub fn clear_pans(&mut self) {
        self.pans.clear();
    }

    /// Blocks to draw highlighted (any order).
    pub fn set_selection(&mut self, blocks: &[usize]) {
        self.selection = blocks.to_vec();
        self.selection.sort_unstable();
        self.selection.dedup();
    }

    pub fn set_theme(&mut self, theme: Theme) {
        if theme != self.theme {
            self.theme = theme;
            self.eq_cache.clear();
        }
    }

    pub fn render(&mut self, doc: &Document, canvas: &mut Pixmap, vp: Viewport) {
        self.frame += 1;
        self.stats = FrameStats::default();
        let bg = self.theme.background;
        canvas.fill(Color::from_rgba8(bg[0], bg[1], bg[2], bg[3]));
        if doc.blocks.is_empty() {
            return;
        }
        let s = vp.px_per_unit;
        let view_h = canvas.height() as f32 / s;
        let first = doc.block_at(vp.scroll_y);
        let last = doc.block_at(vp.scroll_y + view_h);
        let sel = self.theme.selection;
        for i in first..=last.min(doc.blocks.len() - 1) {
            if self.selection.binary_search(&i).is_ok() {
                let (top, bottom) = doc.block_span(i);
                let w = canvas.width() as f32;
                fill_rect(canvas, 0.0, (top - vp.scroll_y) * s, w, (bottom - top) * s, sel);
            }
            self.draw_block(doc, i, canvas, vp);
            self.stats.blocks_drawn += 1;
        }
        // Drop rasters of equations not seen for a while.
        let frame = self.frame;
        self.eq_cache.retain(|_, (_, _, used)| frame - *used < 30);
    }

    fn draw_block(&mut self, doc: &Document, i: usize, canvas: &mut Pixmap, vp: Viewport) {
        let b = &doc.blocks[i];
        let s = vp.px_per_unit;
        let (ox, oy) = doc.content_origin(i);
        let to_px = |x: f32, y: f32| (x * s, (y - vp.scroll_y) * s);
        let avail = doc.width - b.indent;

        // Quote bars.
        for q in 0..b.quote_depth {
            let x = PAGE_PADDING + b.indent - (b.quote_depth - q) as f32 * 18.0 + 3.0;
            let (px, py) = to_px(x, oy - b.space_before * 0.5);
            fill_rect(
                canvas,
                px,
                py,
                3.0f32.max(s * 0.2),
                (b.height + b.space_before) * s,
                self.theme.quote_bar,
            );
        }

        match &b.kind {
            BlockKind::Rule => {
                let (px, py) = to_px(ox, oy);
                fill_rect(
                    canvas,
                    px,
                    py,
                    avail * s,
                    (0.08 * s).max(1.0),
                    self.theme.rule,
                );
            }
            BlockKind::DisplayMath(id) => {
                if let Some(layout) = &b.layout {
                    // Failed equation: drawn as code text.
                    let (px, py) = to_px(ox, oy);
                    fill_rect(
                        canvas,
                        px,
                        py,
                        avail * s,
                        b.height * s,
                        self.theme.code_background,
                    );
                    self.draw_layout(
                        doc,
                        layout,
                        canvas,
                        ox + CODE_PADDING,
                        oy + CODE_PADDING,
                        vp,
                    );
                } else if let Ok(eq) = &doc.equations[*id].typeset {
                    let w = eq.width;
                    let overflow = doc.display_overflow(i);
                    if overflow <= 0.0 {
                        let x = ox + (avail - w) / 2.0;
                        self.draw_equation(*id, &eq.page, canvas, x, oy, s, vp);
                    } else {
                        // Wider than the column: start at the left margin,
                        // shifted by the reader's sideways scroll, with a
                        // fade at each edge that has more to see.
                        let pan = self.pans.get(&i).copied().unwrap_or(0.0).clamp(0.0, overflow);
                        self.draw_equation(*id, &eq.page, canvas, ox - pan, oy, s, vp);
                        let (_, py) = to_px(ox, oy);
                        let h = b.height * s;
                        let bg = self.theme.background;
                        let fade = 40.0; // device pixels
                        if pan > 0.5 {
                            fade_edge(canvas, 0.0, py, fade, h, bg, true);
                        }
                        if pan < overflow - 0.5 {
                            let cw = canvas.width() as f32;
                            fade_edge(canvas, cw - fade, py, fade, h, bg, false);
                        }
                    }
                }
            }
            BlockKind::Table => {
                let t = b.table.as_ref().unwrap();
                let overflow = doc.display_overflow(i);
                let pan = self.pans.get(&i).copied().unwrap_or(0.0).clamp(0.0, overflow);
                let tx = ox - pan;
                let th = theme_rule(&self.theme);
                // Rules: heavier at the top, under the header and at the
                // bottom; light between body rows (no vertical lines).
                let rule = |canvas: &mut Pixmap, y: f32, heavy: bool| {
                    let (px, py) = to_px(tx, y);
                    let h = if heavy { 1.3 } else { 0.7 } * s;
                    fill_rect(canvas, px, py - h / 2.0, t.width * s, h.max(1.0), if heavy { th.0 } else { th.1 });
                };
                if t.header_rows > 0 {
                    // A faint band behind the header.
                    let (px, py) = to_px(tx, oy);
                    let hh: f32 = t.row_h[..t.header_rows.min(t.row_h.len())].iter().sum();
                    fill_rect(canvas, px, py, t.width * s, hh * s, self.theme.code_background);
                }
                rule(canvas, oy, true);
                for (r, row) in t.rows.iter().enumerate() {
                    for (c, cell) in row.iter().enumerate() {
                        self.draw_layout(
                            doc,
                            &cell.layout,
                            canvas,
                            tx + t.col_x[c] + reader_cell_pad_x(),
                            oy + t.row_y[r] + reader_cell_pad_y(),
                            vp,
                        );
                    }
                    let bottom = oy + t.row_y[r] + t.row_h[r];
                    let last = r + 1 == t.rows.len();
                    rule(canvas, bottom, last || r + 1 == t.header_rows);
                }
                if overflow > 0.0 {
                    let (_, py) = to_px(ox, oy);
                    let h = b.height * s;
                    let bg = self.theme.background;
                    let fade = 40.0;
                    if pan > 0.5 {
                        fade_edge(canvas, 0.0, py, fade, h, bg, true);
                    }
                    if pan < overflow - 0.5 {
                        let cw = canvas.width() as f32;
                        fade_edge(canvas, cw - fade, py, fade, h, bg, false);
                    }
                }
            }
            BlockKind::Code => {
                let (px, py) = to_px(ox, oy);
                fill_rect(
                    canvas,
                    px,
                    py,
                    avail * s,
                    b.height * s,
                    self.theme.code_background,
                );
                let layout = b.layout.as_ref().unwrap();
                self.draw_layout(
                    doc,
                    layout,
                    canvas,
                    ox + CODE_PADDING,
                    oy + CODE_PADDING,
                    vp,
                );
            }
            _ => {
                let layout = b.layout.as_ref().unwrap();
                self.draw_layout(doc, layout, canvas, ox, oy, vp);
            }
        }

        if let Some(marker) = &b.marker {
            self.draw_marker(doc, b, marker, canvas, ox, oy, vp);
        }
    }

    fn draw_marker(
        &mut self,
        doc: &Document,
        b: &Block,
        marker: &parley::Layout<Brush>,
        canvas: &mut Pixmap,
        ox: f32,
        oy: f32,
        vp: Viewport,
    ) {
        let first_baseline = match (&b.kind, &b.layout) {
            (BlockKind::DisplayMath(id), _) => doc.equations[*id]
                .typeset
                .as_ref()
                .map(|e| e.baseline * b.fit_scale)
                .unwrap_or(12.0),
            (_, Some(l)) => l.lines().next().map_or(12.0, |l| l.metrics().baseline),
            _ => 12.0,
        };
        let m_base = marker.lines().next().map_or(12.0, |l| l.metrics().baseline);
        let x = ox - marker.width() - 6.0;
        self.draw_layout(doc, marker, canvas, x, oy + first_baseline - m_base, vp);
    }

    fn draw_layout(
        &mut self,
        doc: &Document,
        layout: &parley::Layout<Brush>,
        canvas: &mut Pixmap,
        ox: f32,
        oy: f32,
        vp: Viewport,
    ) {
        let s = vp.px_per_unit;
        let view_top = vp.scroll_y;
        let view_bottom = vp.scroll_y + canvas.height() as f32 / s;
        for line in layout.lines() {
            let m = line.metrics();
            let top = oy + m.block_min_coord;
            let bottom = oy + m.block_max_coord;
            if bottom < view_top || top > view_bottom {
                continue;
            }
            for item in line.items() {
                match item {
                    PositionedLayoutItem::GlyphRun(run) => {
                        let style = run.style();
                        let color = self.theme.ink(style.brush);
                        let font = run.run().font();
                        let size = run.run().font_size();
                        let key_font = (font.data.id(), font.index);
                        let upem = *self.upem.entry(key_font).or_insert_with(|| {
                            ttf_parser::Face::parse(font.data.data(), font.index)
                                .map(|f| f.units_per_em() as f32)
                                .unwrap_or(1000.0)
                        });
                        let k = size * s / upem;
                        let paint = paint_of(color);
                        for g in run.positioned_glyphs() {
                            let key = (key_font.0, key_font.1, g.id);
                            let path = self
                                .glyphs
                                .entry(key)
                                .or_insert_with(|| glyph_path(font.data.data(), font.index, g.id))
                                .as_ref();
                            let Some(path) = path else { continue };
                            let gx = (ox + g.x) * s;
                            let gy = (oy + g.y - vp.scroll_y) * s;
                            self.stats.glyphs_drawn += 1;
                            if vp.interactive {
                                // Mid-pinch every frame has a new size, so a
                                // bitmap cache would only miss: fill directly.
                                let ts = Transform::from_row(k, 0.0, 0.0, -k, gx, gy);
                                canvas.fill_path(path, &paint, FillRule::Winding, ts, None);
                                continue;
                            }
                            // At rest: draw from a cache of glyph bitmaps,
                            // keyed by size and quarter-pixel x offset.
                            let ix = gx.floor();
                            let sub = ((gx - ix) * 4.0).round() as u8 % 4;
                            let iy = gy.round();
                            let bkey = GlyphKey {
                                font: key_font.0,
                                index: key_font.1,
                                glyph: g.id,
                                size_q: (k * upem * 4.0).round() as u32,
                                sub,
                                color,
                            };
                            if !self.bitmaps.contains_key(&bkey) {
                                if self.bitmaps.len() > 20_000 {
                                    self.bitmaps.clear();
                                }
                                let bmp = raster_glyph(path, k, sub as f32 / 4.0, &paint);
                                self.bitmaps.insert(bkey, bmp);
                            }
                            if let Some((dx, dy, bmp)) = &self.bitmaps[&bkey] {
                                canvas.draw_pixmap(
                                    ix as i32 + dx,
                                    iy as i32 + dy,
                                    bmp.as_ref(),
                                    &PixmapPaint::default(),
                                    Transform::identity(),
                                    None,
                                );
                            }
                        }
                        let metrics = run.run().font_metrics();
                        let baseline = oy + run.baseline();
                        if let Some(u) = &style.underline {
                            let off = u.offset.unwrap_or(metrics.underline_offset);
                            let sz = u.size.unwrap_or(metrics.underline_size).max(0.5);
                            let y = (baseline - off - vp.scroll_y) * s;
                            fill_rect(
                                canvas,
                                (ox + run.offset()) * s,
                                y,
                                run.advance() * s,
                                (sz * s).max(1.0),
                                self.theme.ink(u.brush),
                            );
                        }
                        if let Some(st) = &style.strikethrough {
                            let off = st.offset.unwrap_or(metrics.strikethrough_offset);
                            let sz = st.size.unwrap_or(metrics.strikethrough_size).max(0.5);
                            let y = (baseline - off - vp.scroll_y) * s;
                            fill_rect(
                                canvas,
                                (ox + run.offset()) * s,
                                y,
                                run.advance() * s,
                                (sz * s).max(1.0),
                                self.theme.ink(st.brush),
                            );
                        }
                    }
                    PositionedLayoutItem::InlineBox(ib) => {
                        let id = ib.id as usize;
                        if let Ok(eq) = &doc.equations[id].typeset {
                            self.draw_equation(id, &eq.page, canvas, ox + ib.x, oy + ib.y, s, vp);
                        }
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_equation(
        &mut self,
        id: usize,
        page: &typst_layout::Page,
        canvas: &mut Pixmap,
        x: f32,
        y: f32,
        px_per_unit: f32,
        vp: Viewport,
    ) {
        let frame = self.frame;
        let px = (x * vp.px_per_unit).round() as i32;
        let py = ((y - vp.scroll_y) * vp.px_per_unit).round() as i32;
        if let Some((scale, pix, used)) = self.eq_cache.get_mut(&id) {
            *used = frame;
            if (*scale - px_per_unit).abs() < 1e-4 {
                canvas.draw_pixmap(
                    px,
                    py,
                    pix.as_ref(),
                    &PixmapPaint::default(),
                    Transform::identity(),
                    None,
                );
                self.stats.equations_drawn += 1;
                return;
            }
            if vp.interactive {
                let k = px_per_unit / *scale;
                let paint = PixmapPaint {
                    quality: tiny_skia::FilterQuality::Bilinear,
                    ..Default::default()
                };
                let ts = Transform::from_row(k, 0.0, 0.0, k, px as f32, py as f32);
                canvas.draw_pixmap(0, 0, pix.as_ref(), &paint, ts, None);
                self.stats.equations_drawn += 1;
                return;
            }
        }
        let mut pix = typst_render::render(
            page,
            &typst_render::RenderOptions {
                pixel_per_pt: Scalar::new(px_per_unit as f64),
                render_bleed: false,
            },
        );
        recolor_math(&mut pix, &self.theme);
        canvas.draw_pixmap(
            px,
            py,
            pix.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
        self.eq_cache.insert(id, (px_per_unit, pix, frame));
        self.stats.equations_rasterised += 1;
        self.stats.equations_drawn += 1;
    }
}

fn paint_of(c: [u8; 4]) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c[0], c[1], c[2], c[3]);
    p.anti_alias = true;
    p
}

fn reader_cell_pad_x() -> f32 {
    crate::layout::CELL_PAD_X
}

fn reader_cell_pad_y() -> f32 {
    crate::layout::CELL_PAD_Y
}

/// Table rule colours: (heavy, light).
fn theme_rule(t: &Theme) -> ([u8; 4], [u8; 4]) {
    (t.marker, t.rule)
}

/// A strip that fades from the page colour at the outer edge to clear,
/// marking that a wide equation continues past the screen.
fn fade_edge(canvas: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, c: [u8; 4], left: bool) {
    let Some(r) = Rect::from_xywh(x, y, w, h) else { return };
    let solid = Color::from_rgba8(c[0], c[1], c[2], 255);
    let clear = Color::from_rgba8(c[0], c[1], c[2], 0);
    let (a, b) = if left { (solid, clear) } else { (clear, solid) };
    let Some(shader) = tiny_skia::LinearGradient::new(
        tiny_skia::Point::from_xy(x, y),
        tiny_skia::Point::from_xy(x + w, y),
        vec![tiny_skia::GradientStop::new(0.0, a), tiny_skia::GradientStop::new(1.0, b)],
        tiny_skia::SpreadMode::Pad,
        Transform::identity(),
    ) else {
        return;
    };
    let paint = Paint { shader, anti_alias: false, ..Paint::default() };
    canvas.fill_rect(r, &paint, Transform::identity(), None);
}

fn fill_rect(canvas: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, c: [u8; 4]) {
    if let Some(r) = Rect::from_xywh(x, y, w.max(0.5), h.max(0.5)) {
        canvas.fill_rect(r, &paint_of(c), Transform::identity(), None);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct GlyphKey {
    font: u64,
    index: u32,
    glyph: u32,
    /// Font size in quarter pixels.
    size_q: u32,
    /// Horizontal sub-pixel position in quarters.
    sub: u8,
    color: [u8; 4],
}

/// Rasterise one glyph outline (font units, y up) at scale `k` with the pen
/// at (`sub`, 0). Returns the bitmap and its top-left offset from the pen.
fn raster_glyph(path: &Path, k: f32, sub: f32, paint: &Paint) -> Option<(i32, i32, Pixmap)> {
    let b = path.bounds();
    let left = (b.left() * k + sub).floor() as i32 - 1;
    let right = (b.right() * k + sub).ceil() as i32 + 1;
    let top = (-b.bottom() * k).floor() as i32 - 1;
    let bottom = (-b.top() * k).ceil() as i32 + 1;
    let (w, h) = ((right - left).max(1) as u32, (bottom - top).max(1) as u32);
    let mut pix = Pixmap::new(w, h)?;
    let ts = Transform::from_row(k, 0.0, 0.0, -k, sub - left as f32, -top as f32);
    pix.fill_path(path, paint, FillRule::Winding, ts, None);
    Some((left, top, pix))
}

struct Outline(PathBuilder);

impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.quad_to(x1, y1, x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.cubic_to(x1, y1, x2, y2, x, y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

fn glyph_path(data: &[u8], index: u32, glyph: u32) -> Option<Path> {
    let face = ttf_parser::Face::parse(data, index).ok()?;
    let mut b = Outline(PathBuilder::new());
    face.outline_glyph(ttf_parser::GlyphId(glyph as u16), &mut b)?;
    b.0.finish()
}
