//! The reading view's layout. This is where the zoom behaviour lives.
//!
//! Everything is measured in *layout units*: Typst points at the reference
//! font size, which equal Parley pixels at the reference font size. Zooming
//! never changes a font size. It changes `px_per_unit`, the scale the page is
//! drawn at, and the column width in layout units (`screen_px / px_per_unit`).
//!
//! What is done once, when a document opens:
//! - Markdown parsing,
//! - LaTeX -> Typst conversion and typesetting of every equation (kept as
//!   vector frames),
//! - text shaping of every paragraph (Parley keeps the shaped glyphs).
//!
//! What a zoom step does:
//! - re-run Parley's line breaker for the paragraphs on screen (the shaped
//!   glyphs are reused; breaking is a walk over advances), and
//! - schedule the rest of the document, which is re-broken in small chunks
//!   later (`Document::catch_up`). Until then those blocks use a height
//!   estimate, and the scroll position is anchored to the block under the
//!   user's fingers so the estimate never makes the page jump.

use std::ops::Range;

use parley::{
    Alignment, AlignmentOptions, FontContext, FontFamily, FontStyle, FontWeight, InlineBox, Layout,
    LayoutContext, LineHeight, PositionedLayoutItem, StyleProperty, VerticalAlign,
};

use crate::markdown::{self, BlockKind, InlineStyle, ParsedDoc};
use crate::math::{self, EqBox, EqRequest};

/// What a run of text is (body, link, code...), carried through Parley as
/// the text brush. The renderer turns it into a colour with the current
/// `Theme`, so changing theme doesn't touch the layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Brush(pub u8);

pub const TEXT_COLOR: Brush = Brush(0);
pub const LINK_COLOR: Brush = Brush(1);
pub const CODE_COLOR: Brush = Brush(2);
pub const ERROR_COLOR: Brush = Brush(3);
pub const MARKER_COLOR: Brush = Brush(4);

/// Page padding on each side, in layout units (scales with zoom, like CSS em).
pub const PAGE_PADDING: f32 = 14.0;
const LIST_INDENT: f32 = 24.0;
const QUOTE_INDENT: f32 = 18.0;
const CODE_PADDING: f32 = 8.0;

/// Fonts and scratch space shared by all documents. Build once per app.
pub struct Engine {
    font_cx: FontContext,
    layout_cx: LayoutContext<Brush>,
    text_family: String,
    mono_family: String,
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

impl Engine {
    pub fn new() -> Self {
        use parley::fontique::{Blob, Collection, CollectionOptions, SourceCache};
        let mut collection = Collection::new(CollectionOptions {
            shared: false,
            system_fonts: false,
        });
        let mut text_family = None;
        let mut mono_family = None;
        for data in crate::fonts::all() {
            let blob = Blob::new(std::sync::Arc::new(*data));
            for (family, _) in collection.register_fonts(blob, None) {
                let name = collection
                    .family_name(family)
                    .unwrap_or_default()
                    .to_string();
                let key = name.to_lowercase().replace(' ', "");
                if key.contains("mono") {
                    mono_family.get_or_insert(name);
                } else if !key.contains("math") {
                    text_family.get_or_insert(name);
                }
            }
        }
        Engine {
            font_cx: FontContext {
                collection,
                source_cache: SourceCache::default(),
            },
            layout_cx: LayoutContext::new(),
            text_family: text_family.expect("text font registered"),
            mono_family: mono_family.expect("mono font registered"),
        }
    }
}

/// One equation of the document.
pub struct Equation {
    pub latex: String,
    pub display: bool,
    /// Byte range of `$...$` / `$$...$$` in the Markdown source.
    pub src: Range<usize>,
    pub typeset: Result<EqBox, String>,
}

pub struct Block {
    pub kind: BlockKind,
    /// Byte range of the Markdown this block came from.
    pub src: Range<usize>,
    /// Left indent from the column edge, in layout units.
    pub indent: f32,
    pub quote_depth: u8,
    /// Text laid out by Parley (inline equations are U+FFFC).
    pub text: String,
    /// The shaped paragraph. `None` for display math and rules.
    pub layout: Option<Layout<Brush>>,
    pub marker: Option<Layout<Brush>>,
    /// (byte offset in `text`, equation index), for hit testing.
    pub inline_eqs: Vec<(usize, usize)>,
    pub space_before: f32,
    pub space_after: f32,
    /// Height of the content (without spacing) at `broken_width`.
    pub height: f32,
    /// The column width this block was last broken at. If it differs from
    /// the document's width, `height` is an estimate.
    pub broken_width: f32,
    /// The exact height at `broken_width` (estimates are made from this).
    pub broken_height: f32,
    /// For display math: shrink factor so a too-wide equation fits.
    pub fit_scale: f32,
    /// For a table: its cells and their positions.
    pub table: Option<TableLayout>,
}

impl Block {
    /// Blocks whose height depends on the column width.
    pub fn is_text(&self) -> bool {
        self.layout.is_some() || self.table.is_some()
    }
}

/// Space around a cell's text, in layout units.
pub const CELL_PAD_X: f32 = 9.0;
pub const CELL_PAD_Y: f32 = 5.0;

pub struct TableCell {
    pub layout: Layout<Brush>,
    pub text: String,
    pub inline_eqs: Vec<(usize, usize)>,
    /// Width of the text on one line, and of its longest word.
    natural: f32,
    min: f32,
}

/// A table laid out at the current column width. Columns get their natural
/// width when the table fits, otherwise they share the space in proportion
/// (text wraps); if even the longest words don't fit, the table is wider
/// than the column and scrolls sideways like a wide equation.
pub struct TableLayout {
    pub aligns: Vec<markdown::Align>,
    pub header_rows: usize,
    /// rows[r][c]; every row has a cell per column.
    pub rows: Vec<Vec<TableCell>>,
    /// Left edge and width of each column, from the table's left edge.
    pub col_x: Vec<f32>,
    pub col_w: Vec<f32>,
    /// Top edge and height of each row, from the table's top.
    pub row_y: Vec<f32>,
    pub row_h: Vec<f32>,
    pub width: f32,
}

impl TableLayout {
    fn break_to(&mut self, avail: f32) {
        let n = self.aligns.len().max(1);
        let mut nat = vec![0.0f32; n];
        let mut min = vec![0.0f32; n];
        for row in &self.rows {
            for (c, cell) in row.iter().enumerate().take(n) {
                nat[c] = nat[c].max(cell.natural + 2.0 * CELL_PAD_X);
                min[c] = min[c].max(cell.min + 2.0 * CELL_PAD_X);
            }
        }
        // A column of prose shouldn't shrink to its longest word: below
        // about nine words' width it gets very tall. So each column has a
        // floor of COMFORT (or its natural width, if less); columns share
        // the space between floor and natural width, and if even the floors
        // don't fit, the table is wider than the page and scrolls sideways.
        const COMFORT: f32 = 150.0;
        let floor: Vec<f32> = nat.iter().zip(&min).map(|(n, m)| n.min(m.max(COMFORT))).collect();
        let (sum_nat, sum_floor): (f32, f32) = (nat.iter().sum(), floor.iter().sum());
        self.col_w = if sum_nat <= avail {
            nat
        } else if sum_floor < avail && sum_nat > sum_floor {
            let k = (avail - sum_floor) / (sum_nat - sum_floor);
            nat.iter().zip(&floor).map(|(n, f)| f + (n - f) * k).collect()
        } else {
            floor
        };
        let mut x = 0.0;
        self.col_x.clear();
        for w in &self.col_w {
            self.col_x.push(x);
            x += w;
        }
        self.width = x;
        self.row_y.clear();
        self.row_h.clear();
        let mut y = 0.0;
        for row in &mut self.rows {
            let mut h = 0.0f32;
            for (c, cell) in row.iter_mut().enumerate().take(n) {
                let w = (self.col_w[c] - 2.0 * CELL_PAD_X).max(1.0);
                cell.layout.break_all_lines(Some(w));
                let align = match self.aligns.get(c).copied().unwrap_or_default() {
                    markdown::Align::Left => Alignment::Start,
                    markdown::Align::Center => Alignment::Center,
                    markdown::Align::Right => Alignment::End,
                };
                cell.layout.set_alignment(align, AlignmentOptions::default());
                h = h.max(cell.layout.height());
            }
            let h = h + 2.0 * CELL_PAD_Y;
            self.row_y.push(y);
            self.row_h.push(h);
            y += h;
        }
    }

    pub fn height(&self) -> f32 {
        self.row_y.last().copied().unwrap_or(0.0) + self.row_h.last().copied().unwrap_or(0.0)
    }

    /// The cell at a point relative to the table's top-left corner.
    pub fn cell_at(&self, x: f32, y: f32) -> Option<(usize, usize)> {
        let r = self.row_y.iter().rposition(|&ry| ry <= y)?;
        let c = self.col_x.iter().rposition(|&cx| cx <= x)?;
        (y < self.row_y[r] + self.row_h[r] && x < self.col_x[c] + self.col_w[c]).then_some((r, c))
    }
}

pub struct Document {
    pub source: String,
    pub blocks: Vec<Block>,
    pub equations: Vec<Equation>,
    /// Column width in layout units (inside the page padding).
    pub width: f32,
    /// Top of each block (including its space_before), in layout units.
    tops: Vec<f32>,
    pub total_height: f32,
    /// Blocks whose line breaking is stale (broken at another width).
    stale: usize,
    pub timings: Timings,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Timings {
    pub parse_ms: f64,
    pub typeset_ms: f64,
    pub shape_ms: f64,
    pub equations: usize,
    pub failed_equations: usize,
}

fn ms(t: web_time::Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

impl Document {
    /// Parse, typeset and shape a Markdown document. `width` is the initial
    /// column width in layout units.
    pub fn new(engine: &mut Engine, source: String, width: f32) -> Self {
        let mut timings = Timings::default();
        let t = web_time::Instant::now();
        let parsed = markdown::parse(&source);
        timings.parse_ms = ms(t);

        let t = web_time::Instant::now();
        let reqs: Vec<EqRequest> = parsed
            .equations
            .iter()
            .map(|e| EqRequest {
                latex: &e.latex,
                display: e.display,
            })
            .collect();
        let boxes = math::typeset_all(&reqs);
        timings.typeset_ms = ms(t);
        timings.equations = boxes.len();
        timings.failed_equations = boxes.iter().filter(|b| b.is_err()).count();

        let equations: Vec<Equation> = parsed
            .equations
            .iter()
            .zip(boxes)
            .map(|(e, typeset)| Equation {
                latex: e.latex.clone(),
                display: e.display,
                src: e.src.clone(),
                typeset,
            })
            .collect();

        let t = web_time::Instant::now();
        let blocks = shape_blocks(engine, &parsed, &equations);
        timings.shape_ms = ms(t);

        let n = blocks.len();
        let mut doc = Document {
            source,
            blocks,
            equations,
            width: width.max(40.0),
            tops: vec![0.0; n + 1],
            total_height: 0.0,
            stale: 0,
            timings,
        };
        doc.break_range(0..n);
        doc.recompute_tops();
        doc
    }

    pub fn top_of(&self, block: usize) -> f32 {
        self.tops[block]
    }

    /// Index of the block at document y (layout units).
    pub fn block_at(&self, y: f32) -> usize {
        let i = self.tops.partition_point(|&t| t <= y);
        i.saturating_sub(1).min(self.blocks.len().saturating_sub(1))
    }

    /// Change the column width (a zoom step or a rotation).
    ///
    /// Blocks overlapping `visible` (document y range in layout units, as
    /// measured *before* the change) are re-broken now. Everything else is
    /// marked stale with an estimated height. Returns the new document y of
    /// `anchor_y`: the point under the pinch centre stays put if the caller
    /// scrolls so that this y is where `anchor_y` was on screen.
    pub fn set_width(&mut self, width: f32, visible: Range<f32>, anchor_y: f32) -> f32 {
        let width = width.max(40.0);
        if (width - self.width).abs() < 0.01 {
            return anchor_y;
        }
        // Remember where the anchor sits inside its block, as a fraction.
        let anchor_block = self.block_at(anchor_y);
        let a_top = self.tops[anchor_block];
        let a_h = (self.tops[anchor_block + 1] - a_top).max(1.0);
        let frac = ((anchor_y - a_top) / a_h).clamp(0.0, 1.0);

        let first = self.block_at(visible.start);
        // The screen will show more (or fewer) blocks after the change; the
        // number visible scales roughly with the width ratio. Re-break a
        // generous window so the first frame after the zoom is exact.
        let span = self.block_at(visible.end).saturating_sub(first) + 1;
        let ratio = (self.width / width).max(1.0);
        let extra = ((span as f32) * ratio).ceil() as usize + 2;
        let start = first.saturating_sub(2);
        let end = (first + extra).min(self.blocks.len());

        let old = self.width;
        self.width = width;
        // Estimate stale heights: text area is roughly constant, so a
        // paragraph's height scales with old_width / new_width, but never
        // below one line.
        for (i, b) in self.blocks.iter_mut().enumerate() {
            if i >= start && i < end {
                continue;
            }
            if b.is_text() && (b.broken_width - width).abs() > 0.01 {
                let line = first_line_height(b);
                b.height = (b.broken_height * (b.broken_width.max(1.0) / width)).max(line);
            }
        }
        let _ = old;
        self.break_range(start..end);
        self.stale = self
            .blocks
            .iter()
            .filter(|b| b.is_text() && (b.broken_width - self.width).abs() > 0.01)
            .count();
        self.recompute_tops();

        let a_top = self.tops[anchor_block];
        let a_h = (self.tops[anchor_block + 1] - a_top).max(1.0);
        a_top + frac * a_h
    }

    /// Re-break up to `max_blocks` stale blocks, nearest to `near_y` first.
    /// Returns the change in document y of `near_y` so the caller can keep
    /// the view still (blocks above the view changing height would otherwise
    /// shift the content).
    pub fn catch_up(&mut self, max_blocks: usize, near_y: f32) -> f32 {
        if self.stale == 0 {
            return 0.0;
        }
        let near = self.block_at(near_y);
        let frac_top = self.tops[near];
        let offset_in = near_y - frac_top;
        let mut done = 0;
        let mut radius = 0usize;
        let n = self.blocks.len();
        while done < max_blocks && radius < n {
            for i in [near.wrapping_add(radius), near.wrapping_sub(radius)] {
                if i < n && done < max_blocks {
                    let b = &self.blocks[i];
                    if b.is_text() && (b.broken_width - self.width).abs() > 0.01 {
                        self.break_range(i..i + 1);
                        done += 1;
                    }
                }
                if radius == 0 {
                    break;
                }
            }
            radius += 1;
        }
        self.stale = self.stale.saturating_sub(done);
        self.recompute_tops();
        (self.tops[near] + offset_in) - near_y
    }

    pub fn stale_blocks(&self) -> usize {
        self.stale
    }

    /// Re-break every block now (used for measuring and for tests).
    pub fn relayout_all(&mut self, width: f32) {
        self.width = width.max(40.0);
        let n = self.blocks.len();
        self.break_range(0..n);
        self.stale = 0;
        self.recompute_tops();
    }

    fn break_range(&mut self, range: Range<usize>) {
        let width = self.width;
        for i in range {
            let eqs = &self.equations;
            let b = &mut self.blocks[i];
            let avail = (width - b.indent).max(20.0);
            match &b.kind {
                BlockKind::DisplayMath(id) => {
                    let (w, h) = match &eqs[*id].typeset {
                        Ok(eq) => (eq.width, eq.height),
                        Err(_) => (avail, 0.0),
                    };
                    // Never shrunk to fit: a display equation grows with the
                    // zoom like the text, and one wider than the column
                    // scrolls sideways (see `display_overflow`).
                    let _ = w;
                    b.fit_scale = 1.0;
                    if let Some(layout) = &mut b.layout {
                        // Failed equation shown as code text.
                        layout.break_all_lines(Some(avail - 2.0 * CODE_PADDING));
                        b.height = layout.height() + 2.0 * CODE_PADDING;
                    } else {
                        b.height = h * b.fit_scale;
                    }
                }
                BlockKind::Rule => b.height = 1.0,
                BlockKind::Table => {
                    let t = b.table.as_mut().unwrap();
                    t.break_to(avail);
                    b.height = t.height();
                }
                BlockKind::Code => {
                    let layout = b.layout.as_mut().unwrap();
                    layout.break_all_lines(Some(avail - 2.0 * CODE_PADDING));
                    b.height = layout.height() + 2.0 * CODE_PADDING;
                }
                _ => {
                    let layout = b.layout.as_mut().unwrap();
                    layout.break_all_lines(Some(avail));
                    layout.set_alignment(Alignment::Start, AlignmentOptions::default());
                    b.height = layout.height();
                }
            }
            b.broken_width = width;
            b.broken_height = b.height;
        }
    }

    fn recompute_tops(&mut self) {
        let mut y = PAGE_PADDING;
        for (i, b) in self.blocks.iter().enumerate() {
            self.tops[i] = y;
            y += b.space_before + b.height + b.space_after;
        }
        let n = self.blocks.len();
        self.tops[n] = y;
        self.total_height = y + PAGE_PADDING;
    }

    /// The document's headings, in order: the table of contents.
    pub fn outline(&self) -> Vec<OutlineEntry> {
        self.blocks
            .iter()
            .enumerate()
            .filter_map(|(i, b)| match b.kind {
                BlockKind::Heading(level) => Some(OutlineEntry {
                    level,
                    title: self.plain_text(i),
                    block: i,
                }),
                _ => None,
            })
            .collect()
    }

    /// A block's text for display outside the page (the outline): inline
    /// equations come back as readable plain text (`$S^{n-1}$` -> `Sⁿ⁻¹`).
    pub fn plain_text(&self, block: usize) -> String {
        let b = &self.blocks[block];
        let mut out = String::with_capacity(b.text.len());
        let mut last = 0;
        for &(at, id) in &b.inline_eqs {
            out.push_str(&b.text[last..at]);
            out.push_str(&crate::plain::latex_to_plain(&self.equations[id].latex));
            last = at + markdown::OBJECT_REPLACEMENT.len_utf8();
        }
        out.push_str(&b.text[last..]);
        out
    }

    /// A heading's own Markdown, without the `#`s (inline math kept).
    pub fn heading_markdown(&self, block: usize) -> String {
        let b = &self.blocks[block];
        let src = self.source.get(b.src.clone()).unwrap_or("");
        let line = src.lines().next().unwrap_or("").trim();
        let line = line.trim_start_matches('#').trim();
        // An ATX closing sequence: "## Title ##".
        let line = match line.rfind(" #") {
            Some(i) if line[i..].trim_start().chars().all(|c| c == '#') => line[..i].trim_end(),
            _ => line,
        };
        line.to_string()
    }

    /// The outline entry the reader is in at document y: the last heading
    /// at or above it. `None` before the first heading.
    pub fn section_at(
        outline: &[OutlineEntry],
        tops: impl Fn(usize) -> f32,
        y: f32,
    ) -> Option<usize> {
        outline.iter().rposition(|e| tops(e.block) <= y)
    }

    /// Finish any line breaking left over from a zoom, so every block's
    /// position is exact (needed before jumping to a far-away block).
    pub fn settle(&mut self) {
        if self.stale > 0 {
            let w = self.width;
            self.relayout_all(w);
        }
    }

    /// How far a display equation sticks out past the column (layout units;
    /// 0 for other blocks and for equations that fit). The reader can pan it
    /// sideways by up to this much.
    pub fn display_overflow(&self, block: usize) -> f32 {
        let b = &self.blocks[block];
        if let Some(t) = &b.table {
            return (t.width - (self.width - b.indent)).max(0.0);
        }
        match &b.kind {
            BlockKind::DisplayMath(id) => match &self.equations[*id].typeset {
                Ok(eq) => (eq.width - (self.width - b.indent)).max(0.0),
                Err(_) => 0.0,
            },
            _ => 0.0,
        }
    }

    /// Vertical extent of a block, gaps included (layout units): selected
    /// neighbours join into one band.
    pub fn block_span(&self, block: usize) -> (f32, f32) {
        (self.tops[block], self.tops[block + 1])
    }

    /// The Markdown source behind a set of blocks, in document order.
    /// Neighbouring blocks are taken as one stretch of the source, so a
    /// selection from a heading to the end of a list copies exactly what's
    /// in the file between them (markers, `$$` and all).
    pub fn blocks_markdown(&self, blocks: &[usize]) -> String {
        let mut idx: Vec<usize> = blocks
            .iter()
            .copied()
            .filter(|&i| i < self.blocks.len())
            .collect();
        idx.sort_unstable();
        idx.dedup();
        // Runs of neighbouring blocks -> source ranges.
        let mut ranges: Vec<Range<usize>> = Vec::new();
        let mut prev: Option<usize> = None;
        for &i in &idx {
            let r = self.blocks[i].src.clone();
            match (prev, ranges.last_mut()) {
                (Some(p), Some(last)) if p + 1 == i => {
                    last.start = last.start.min(r.start);
                    last.end = last.end.max(r.end);
                }
                _ => ranges.push(r),
            }
            prev = Some(i);
        }
        // Blocks can share source (a paragraph split by display math, a
        // list item): merge overlapping stretches.
        ranges.sort_by_key(|r| r.start);
        let mut merged: Vec<Range<usize>> = Vec::new();
        for r in ranges {
            match merged.last_mut() {
                Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
                _ => merged.push(r),
            }
        }
        merged
            .iter()
            .filter_map(|r| self.source.get(r.clone()))
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    /// Where a block's content starts (after its space_before), in layout units.
    pub fn content_origin(&self, block: usize) -> (f32, f32) {
        let b = &self.blocks[block];
        (PAGE_PADDING + b.indent, self.tops[block] + b.space_before)
    }
}

fn first_line_height(b: &Block) -> f32 {
    b.layout
        .as_ref()
        .and_then(|l| l.lines().next())
        .map_or(20.0, |l| l.metrics().line_height)
}

fn shape_blocks(engine: &mut Engine, parsed: &ParsedDoc, equations: &[Equation]) -> Vec<Block> {
    let mut out = Vec::with_capacity(parsed.blocks.len());
    for pb in &parsed.blocks {
        let indent = pb.list_depth as f32 * LIST_INDENT + pb.quote_depth as f32 * QUOTE_INDENT;
        let (space_before, space_after) = match pb.kind {
            BlockKind::Heading(1) => (18.0, 6.0),
            BlockKind::Heading(_) => (14.0, 4.0),
            BlockKind::DisplayMath(_) => (6.0, 6.0),
            BlockKind::Code => (6.0, 6.0),
            BlockKind::Rule => (10.0, 10.0),
            BlockKind::Table => (8.0, 8.0),
            BlockKind::Paragraph if pb.list_depth > 0 => (3.0, 3.0),
            BlockKind::Paragraph => (5.0, 5.0),
        };
        let mut block = Block {
            kind: pb.kind.clone(),
            src: pb.src.clone(),
            indent,
            quote_depth: pb.quote_depth,
            text: String::new(),
            layout: None,
            marker: None,
            inline_eqs: Vec::new(),
            space_before,
            space_after,
            height: 0.0,
            broken_width: 0.0,
            broken_height: 0.0,
            fit_scale: 1.0,
            table: None,
        };
        match &pb.kind {
            BlockKind::Rule => {}
            BlockKind::Table => {
                let pt = pb.table.clone().unwrap_or_default();
                let ncols = pt.aligns.len().max(pt.rows.iter().map(|r| r.len()).max().unwrap_or(0)).max(1);
                let mut aligns = pt.aligns.clone();
                aligns.resize(ncols, markdown::Align::Left);
                let rows = pt
                    .rows
                    .iter()
                    .enumerate()
                    .map(|(r, row)| {
                        (0..ncols)
                            .map(|c| {
                                let pc = row.get(c).cloned().unwrap_or_default();
                                let mut spans = pc.spans.clone();
                                if r < pt.header_rows {
                                    // Header cells bold, whatever the spans say.
                                    spans.push(markdown::Span {
                                        range: 0..pc.text.len(),
                                        style: InlineStyle { bold: true, ..Default::default() },
                                    });
                                }
                                let (text, spans, inline) =
                                    substitute_failed_inline(&pc.text, spans, &pc.inline_eqs, equations);
                                let mut layout = build_layout(engine, &text, &spans, &inline, equations, 1.0);
                                layout.break_all_lines(None);
                                let natural = layout.width();
                                layout.break_all_lines(Some(0.0));
                                let min = layout.width();
                                TableCell { layout, text, inline_eqs: inline, natural, min }
                            })
                            .collect()
                    })
                    .collect();
                block.table = Some(TableLayout {
                    aligns,
                    header_rows: pt.header_rows,
                    rows,
                    col_x: Vec::new(),
                    col_w: Vec::new(),
                    row_y: Vec::new(),
                    row_h: Vec::new(),
                    width: 0.0,
                });
            }
            BlockKind::DisplayMath(id) => {
                if let Err(err) = &equations[*id].typeset {
                    // Show the LaTeX itself, so nothing is lost.
                    let text = format!("$${}$$\n{}", equations[*id].latex, err);
                    let spans = vec![markdown::Span {
                        range: 0..text.len(),
                        style: InlineStyle {
                            code: true,
                            error: true,
                            ..Default::default()
                        },
                    }];
                    block.layout = Some(build_layout(engine, &text, &spans, &[], equations, 0.85));
                    block.text = text;
                }
            }
            _ => {
                let size = match pb.kind {
                    BlockKind::Heading(1) => 1.6,
                    BlockKind::Heading(2) => 1.35,
                    BlockKind::Heading(3) => 1.18,
                    BlockKind::Heading(_) => 1.05,
                    BlockKind::Code => 0.85,
                    _ => 1.0,
                };
                let mut spans = pb.spans.clone();
                if let BlockKind::Heading(_) = pb.kind {
                    for s in &mut spans {
                        s.style.bold = true;
                    }
                }
                // Failed inline equations become red LaTeX text in place.
                let (text, spans, inline) =
                    substitute_failed_inline(&pb.text, spans, &pb.inline_eqs, equations);
                block.layout = Some(build_layout(
                    engine, &text, &spans, &inline, equations, size,
                ));
                block.inline_eqs = inline;
                block.text = text;
            }
        }
        if let Some(m) = &pb.marker {
            let spans = vec![markdown::Span {
                range: 0..m.len(),
                style: InlineStyle::default(),
            }];
            let mut l = build_layout(engine, m, &spans, &[], equations, 1.0);
            l.break_all_lines(None);
            block.marker = Some(l);
        }
        out.push(block);
    }
    out
}

fn substitute_failed_inline(
    text: &str,
    mut spans: Vec<markdown::Span>,
    inline: &[(usize, usize)],
    equations: &[Equation],
) -> (String, Vec<markdown::Span>, Vec<(usize, usize)>) {
    if inline.iter().all(|(_, id)| equations[*id].typeset.is_ok()) {
        return (text.to_string(), spans, inline.to_vec());
    }
    let mut out = String::with_capacity(text.len());
    let mut new_inline = Vec::new();
    let mut extra_spans = Vec::new();
    let mut last = 0;
    // Shift existing spans as we grow the text.
    let mut shifts: Vec<(usize, isize)> = Vec::new();
    for &(at, id) in inline {
        out.push_str(&text[last..at]);
        match &equations[id].typeset {
            Ok(_) => {
                new_inline.push((out.len(), id));
                out.push(markdown::OBJECT_REPLACEMENT);
            }
            Err(_) => {
                let shown = format!("${}$", equations[id].latex);
                let start = out.len();
                out.push_str(&shown);
                extra_spans.push(markdown::Span {
                    range: start..out.len(),
                    style: InlineStyle {
                        code: true,
                        error: true,
                        ..Default::default()
                    },
                });
                shifts.push((
                    at,
                    shown.len() as isize - markdown::OBJECT_REPLACEMENT.len_utf8() as isize,
                ));
            }
        }
        last = at + markdown::OBJECT_REPLACEMENT.len_utf8();
    }
    out.push_str(&text[last..]);
    let shift_of = |pos: usize| -> isize {
        shifts
            .iter()
            .filter(|(at, _)| *at < pos)
            .map(|(_, d)| *d)
            .sum()
    };
    for s in &mut spans {
        s.range = (s.range.start as isize + shift_of(s.range.start)) as usize
            ..(s.range.end as isize + shift_of(s.range.end)) as usize;
    }
    spans.extend(extra_spans);
    (out, spans, new_inline)
}

fn build_layout(
    engine: &mut Engine,
    text: &str,
    spans: &[markdown::Span],
    inline: &[(usize, usize)],
    equations: &[Equation],
    size: f32,
) -> Layout<Brush> {
    let text_family = engine.text_family.clone();
    let mono_family = engine.mono_family.clone();
    let mut builder = engine
        .layout_cx
        .ranged_builder(&mut engine.font_cx, text, 1.0, false);
    builder.push_default(StyleProperty::FontFamily(FontFamily::named(&text_family)));
    builder.push_default(StyleProperty::FontSize(math::REF_SIZE * size));
    builder.push_default(StyleProperty::Brush(TEXT_COLOR));
    builder.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(1.4)));
    for s in spans {
        let r = s.range.clone();
        if r.is_empty() {
            continue;
        }
        let st = s.style;
        if st.bold {
            builder.push(StyleProperty::FontWeight(FontWeight::BOLD), r.clone());
        }
        if st.italic {
            builder.push(StyleProperty::FontStyle(FontStyle::Italic), r.clone());
        }
        if st.code {
            builder.push(
                StyleProperty::FontFamily(FontFamily::named(&mono_family)),
                r.clone(),
            );
            builder.push(
                StyleProperty::FontSize(math::REF_SIZE * size * 0.88),
                r.clone(),
            );
            builder.push(StyleProperty::Brush(CODE_COLOR), r.clone());
        }
        if st.link {
            builder.push(StyleProperty::Brush(LINK_COLOR), r.clone());
            builder.push(StyleProperty::Underline(true), r.clone());
        }
        if st.strike {
            builder.push(StyleProperty::Strikethrough(true), r.clone());
        }
        if st.error {
            builder.push(StyleProperty::Brush(ERROR_COLOR), r.clone());
        }
    }
    for &(at, id) in inline {
        if let Ok(eq) = &equations[id].typeset {
            builder.push_inline_box(InlineBox {
                id: id as u64,
                index: at,
                width: eq.width,
                height: eq.height,
                baseline: Some(eq.baseline),
                vertical_align: VerticalAlign::BASELINE,
            });
        }
    }
    builder.build(text)
}

/// One heading in the table of contents.
#[derive(Clone, Debug, PartialEq)]
pub struct OutlineEntry {
    /// 1 for `#`, 2 for `##`, ...
    pub level: u8,
    pub title: String,
    /// Index of the heading's block.
    pub block: usize,
}

/// What a tap landed on, with the source text to hand to an AI.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub block: usize,
    pub kind: HitKind,
    /// The Markdown of the whole block (paragraph, list item, heading...).
    pub block_markdown: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum HitKind {
    /// An equation: its index and its LaTeX source.
    Equation {
        id: usize,
        latex: String,
        display: bool,
    },
    /// Text: the word under the finger (if any).
    Text { word: Option<String> },
}

impl Hit {
    /// The text an AI would get as context.
    pub fn context(&self) -> String {
        match &self.kind {
            HitKind::Equation { latex, display, .. } => {
                let eq = if *display {
                    format!("$${latex}$$")
                } else {
                    format!("${latex}$")
                };
                format!(
                    "Equation: {eq}\n\nFrom this passage:\n{}",
                    self.block_markdown
                )
            }
            HitKind::Text { word: Some(w) } => {
                format!("Passage (tapped \"{w}\"):\n{}", self.block_markdown)
            }
            HitKind::Text { word: None } => format!("Passage:\n{}", self.block_markdown),
        }
    }
}

impl Document {
    /// Hit-test a point in document coordinates (layout units).
    pub fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        if self.blocks.is_empty() || y < 0.0 || y > self.total_height {
            return None;
        }
        let i = self.block_at(y);
        let b = &self.blocks[i];
        let (ox, oy) = self.content_origin(i);
        let block_markdown = self
            .source
            .get(b.src.clone())
            .unwrap_or("")
            .trim()
            .to_string();
        if let BlockKind::DisplayMath(id) = b.kind {
            let e = &self.equations[id];
            return Some(Hit {
                block: i,
                kind: HitKind::Equation {
                    id,
                    latex: e.latex.clone(),
                    display: true,
                },
                block_markdown,
            });
        }
        if let Some(t) = &b.table {
            // A tap in a cell: its equation if on one, else the cell's word;
            // either way the context is the whole table's Markdown.
            let (lx, ly) = (x - ox, y - oy);
            let Some((r, c)) = t.cell_at(lx, ly) else {
                return Some(Hit { block: i, kind: HitKind::Text { word: None }, block_markdown });
            };
            let cell = &t.rows[r][c];
            let (cx, cy) = (lx - t.col_x[c] - CELL_PAD_X, ly - t.row_y[r] - CELL_PAD_Y);
            for line in cell.layout.lines() {
                for item in line.items() {
                    if let PositionedLayoutItem::InlineBox(ib) = item
                        && cx >= ib.x - 2.0
                        && cx <= ib.x + ib.width + 2.0
                        && cy >= ib.y - 2.0
                        && cy <= ib.y + ib.height + 2.0
                    {
                        let id = ib.id as usize;
                        let e = &self.equations[id];
                        return Some(Hit {
                            block: i,
                            kind: HitKind::Equation { id, latex: e.latex.clone(), display: false },
                            block_markdown,
                        });
                    }
                }
            }
            let cursor = parley::Cursor::from_point(&cell.layout, cx, cy);
            let word = word_at(&cell.text, cursor.index());
            return Some(Hit { block: i, kind: HitKind::Text { word }, block_markdown });
        }
        let layout = b.layout.as_ref()?;
        let (lx, ly) = (x - ox, y - oy);
        // Inline equations first: a tap anywhere in an equation's box counts.
        for line in layout.lines() {
            for item in line.items() {
                if let PositionedLayoutItem::InlineBox(ib) = item {
                    let pad = 2.0;
                    if lx >= ib.x - pad
                        && lx <= ib.x + ib.width + pad
                        && ly >= ib.y - pad
                        && ly <= ib.y + ib.height + pad
                    {
                        let id = ib.id as usize;
                        let e = &self.equations[id];
                        return Some(Hit {
                            block: i,
                            kind: HitKind::Equation {
                                id,
                                latex: e.latex.clone(),
                                display: false,
                            },
                            block_markdown,
                        });
                    }
                }
            }
        }
        let cursor = parley::Cursor::from_point(layout, lx, ly);
        let word = word_at(&b.text, cursor.index());
        Some(Hit {
            block: i,
            kind: HitKind::Text { word },
            block_markdown,
        })
    }
}

fn word_at(text: &str, index: usize) -> Option<String> {
    let index = index.min(text.len());
    let is_word = |c: char| c.is_alphanumeric() || c == '\'' || c == '-';
    let start = text[..index]
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_word(*c))
        .last()
        .map_or(index, |(i, _)| i);
    let end = text[index..]
        .char_indices()
        .find(|(_, c)| !is_word(*c))
        .map_or(text.len(), |(i, _)| index + i);
    let w = text[start..end].trim_matches(|c: char| c == '\'' || c == '-');
    (!w.is_empty()).then(|| w.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MD: &str = "# Heading\n\nSome text with $x^2$ inline and more words to wrap the line around a bit.\n\n$$\\sum_{i=1}^n i = \\frac{n(n+1)}{2}$$\n\n- item with $\\alpha$\n- item two\n\nBroken $\\notacommand x$ math.\n";

    fn doc(width: f32) -> (Engine, Document) {
        let mut e = Engine::new();
        let d = Document::new(&mut e, MD.to_string(), width);
        (e, d)
    }

    #[test]
    fn builds_blocks_and_equations() {
        let (_e, d) = doc(300.0);
        assert_eq!(d.equations.len(), 4);
        assert!(d.equations[0].typeset.is_ok());
        assert!(d.equations[1].typeset.is_ok());
        assert!(
            d.equations[3].typeset.is_err(),
            "broken LaTeX should fail cleanly"
        );
        // The failed equation is shown as text, not lost.
        assert!(d.blocks.last().unwrap().text.contains("\\notacommand x"));
        assert!(d.total_height > 100.0);
    }

    #[test]
    fn narrower_column_is_taller_and_equations_keep_size() {
        let (_e, mut d) = doc(600.0);
        let wide = d.total_height;
        let eq_w = d.equations[0].typeset.as_ref().unwrap().width;
        d.relayout_all(150.0);
        assert!(d.total_height > wide);
        assert_eq!(d.equations[0].typeset.as_ref().unwrap().width, eq_w);
    }

    #[test]
    fn lazy_zoom_matches_full_relayout_after_catch_up() {
        let (_e, mut d) = doc(600.0);
        let mut full = doc(250.0).1;
        full.relayout_all(250.0);
        d.set_width(250.0, 0.0..50.0, 10.0);
        while d.stale_blocks() > 0 {
            d.catch_up(1, 10.0);
        }
        assert!((d.total_height - full.total_height).abs() < 0.01);
    }

    #[test]
    fn repeated_zoom_steps_keep_estimates_sane() {
        // Many small steps (a pinch) must not compound the height estimates
        // of blocks that haven't been re-broken yet.
        let md = MD.repeat(40);
        let mut e = Engine::new();
        let mut d = Document::new(&mut e, md.clone(), 400.0);
        let mut w = 400.0;
        for _ in 0..30 {
            w *= 0.97;
            d.set_width(w, 0.0..100.0, 50.0);
        }
        let mut exact = Document::new(&mut e, md, w);
        exact.relayout_all(w);
        let ratio = d.total_height / exact.total_height;
        assert!(ratio > 0.7 && ratio < 1.4, "estimate off by {ratio}");
    }

    #[test]
    fn tap_finds_equation_and_word() {
        let (_e, d) = doc(400.0);
        // The display equation block.
        let i = d
            .blocks
            .iter()
            .position(|b| matches!(b.kind, BlockKind::DisplayMath(_)))
            .unwrap();
        let (x, y) = d.content_origin(i);
        let hit = d.hit(x + 5.0, y + 5.0).unwrap();
        assert!(matches!(hit.kind, HitKind::Equation { display: true, .. }));
        assert!(hit.context().contains("\\frac{n(n+1)}{2}"));

        // The first paragraph: find the inline box and tap it.
        let p = 1;
        let (ox, oy) = d.content_origin(p);
        let layout = d.blocks[p].layout.as_ref().unwrap();
        let ib = layout
            .lines()
            .flat_map(|l| l.items().collect::<Vec<_>>())
            .find_map(|it| match it {
                PositionedLayoutItem::InlineBox(b) => Some(b),
                _ => None,
            })
            .unwrap();
        let hit = d
            .hit(ox + ib.x + ib.width / 2.0, oy + ib.y + ib.height / 2.0)
            .unwrap();
        assert_eq!(
            hit.kind,
            HitKind::Equation {
                id: 0,
                latex: "x^2".into(),
                display: false
            }
        );
        assert!(hit.block_markdown.starts_with("Some text with $x^2$"));

        // A word.
        let hit = d.hit(ox + 2.0, oy + 8.0).unwrap();
        assert_eq!(
            hit.kind,
            HitKind::Text {
                word: Some("Some".into())
            }
        );
    }

    #[test]
    fn outline_lists_headings_with_math_as_latex() {
        let md = "# One\n\ntext\n\n## Two $x^2$\n\nmore\n\n### Three\n\n# Four\n";
        let mut e = Engine::new();
        let mut d = Document::new(&mut e, md.to_string(), 300.0);
        let o = d.outline();
        let titles: Vec<_> = o.iter().map(|e| (e.level, e.title.as_str())).collect();
        assert_eq!(
            titles,
            vec![(1, "One"), (2, "Two x²"), (3, "Three"), (1, "Four")]
        );
        assert!(matches!(d.blocks[o[2].block].kind, BlockKind::Heading(3)));
        // The section at a point is the last heading above it.
        let top = |i: usize| d.top_of(i);
        assert_eq!(Document::section_at(&o, top, 0.0), None);
        assert_eq!(
            Document::section_at(&o, top, d.top_of(o[1].block) + 1.0),
            Some(1)
        );
        assert_eq!(Document::section_at(&o, top, d.total_height), Some(3));
        // Settling after a lazy zoom makes positions exact.
        d.set_width(120.0, 0.0..10.0, 0.0);
        d.settle();
        assert_eq!(d.stale_blocks(), 0);
    }

    #[test]
    fn word_boundaries() {
        assert_eq!(word_at("hello world", 7).as_deref(), Some("world"));
        assert_eq!(word_at("hello world", 5).as_deref(), Some("hello"));
        assert_eq!(word_at("a, b", 2), None);
    }

    #[test]
    fn tables_get_aligned_columns_wrap_and_scroll() {
        let md = "| Space | $H_0$ | $H_1$ |\n|:--|:-:|--:|\n| $S^2$ | $\\mathbb{Z}$ | $0$ |\n| $T^2$ | $\\mathbb{Z}$ | $\\mathbb{Z}^2$ |\n\n\
| A | B |\n|--|--|\n| a long cell of words that has to wrap when the column is narrow | short |\n";
        let mut e = Engine::new();
        let mut d = Document::new(&mut e, md.to_string(), 400.0);
        d.relayout_all(400.0);
        let tb: Vec<usize> = (0..d.blocks.len()).filter(|&i| d.blocks[i].kind == BlockKind::Table).collect();
        assert_eq!(tb.len(), 2);
        let t = d.blocks[tb[0]].table.as_ref().unwrap();
        assert_eq!((t.rows.len(), t.col_w.len(), t.header_rows), (3, 3, 1));
        // Columns sit side by side and every row is as tall as its tallest cell.
        assert!(t.col_x[1] >= t.col_x[0] + t.col_w[0] - 0.01);
        assert!(t.rows.iter().all(|r| r.len() == 3));
        assert!((d.blocks[tb[0]].height - t.height()).abs() < 0.01);
        assert!(t.width < 400.0, "a small table keeps its natural width");
        assert_eq!(d.display_overflow(tb[0]), 0.0);
        // Equations in cells are typeset, at the page's size.
        let mut boxes = 0;
        for row in &t.rows {
            for cell in row {
                for line in cell.layout.lines() {
                    boxes += line.items().filter(|it| matches!(it, PositionedLayoutItem::InlineBox(_))).count();
                }
            }
        }
        assert_eq!(boxes, 8);

        // Narrow: the long cell wraps, the table fits.
        d.relayout_all(1000.0);
        let wide_h = d.blocks[tb[1]].height;
        d.relayout_all(260.0);
        let t2 = d.blocks[tb[1]].table.as_ref().unwrap();
        assert!(d.blocks[tb[1]].height > wide_h * 1.5, "long cell wraps");
        assert!(t2.width <= 260.0 + 0.01);
        assert_eq!(d.display_overflow(tb[1]), 0.0);

        // Very narrow: longest words don't fit, so the table scrolls.
        d.relayout_all(60.0);
        assert!(d.display_overflow(tb[0]) > 0.0);

        // A tap in a cell gives the whole table's Markdown.
        d.relayout_all(400.0);
        let (ox, oy) = d.content_origin(tb[0]);
        let t = d.blocks[tb[0]].table.as_ref().unwrap();
        let h = d
            .hit(ox + t.col_x[0] + 12.0, oy + t.row_y[0] + t.row_h[0] / 2.0)
            .unwrap();
        assert!(h.block_markdown.starts_with("| Space"));
        assert!(h.block_markdown.ends_with("$\\mathbb{Z}^2$ |"));
        assert!(matches!(h.kind, HitKind::Text { word: Some(ref w) } if w == "Space"));
    }

}
