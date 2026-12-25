//! Markdown (CommonMark + `$...$` / `$$...$$` math) into a flat list of
//! blocks. Each block keeps the byte range of the Markdown that produced it,
//! and each equation keeps its LaTeX, so a tap can hand back the source.

use std::ops::Range;

use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct InlineStyle {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub link: bool,
    pub strike: bool,
    /// Shown in place of an equation that failed to typeset.
    pub error: bool,
}

#[derive(Clone, Debug)]
pub struct Span {
    pub range: Range<usize>,
    pub style: InlineStyle,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BlockKind {
    Paragraph,
    Heading(u8),
    Code,
    Rule,
    /// A display equation; the index is into `ParsedDoc::equations`.
    DisplayMath(usize),
}

#[derive(Clone, Debug)]
pub struct ParsedBlock {
    pub kind: BlockKind,
    /// Byte range in the Markdown source.
    pub src: Range<usize>,
    /// Nesting depth of lists (for indentation).
    pub list_depth: u8,
    /// Nesting depth of block quotes.
    pub quote_depth: u8,
    /// List marker ("•", "3.") for the first block of a list item.
    pub marker: Option<String>,
    /// Text to lay out. Inline equations are U+FFFC placeholders.
    pub text: String,
    pub spans: Vec<Span>,
    /// (byte offset of the U+FFFC in `text`, equation index).
    pub inline_eqs: Vec<(usize, usize)>,
}

#[derive(Clone, Debug)]
pub struct ParsedEquation {
    pub latex: String,
    pub display: bool,
    /// Byte range of the whole `$...$` in the Markdown source.
    pub src: Range<usize>,
}

#[derive(Default, Debug)]
pub struct ParsedDoc {
    pub blocks: Vec<ParsedBlock>,
    pub equations: Vec<ParsedEquation>,
}

pub const OBJECT_REPLACEMENT: char = '\u{FFFC}';

struct ListState {
    next: Option<u64>,
}

struct Builder {
    doc: ParsedDoc,
    open: Option<ParsedBlock>,
    style_stack: Vec<InlineStyle>,
    lists: Vec<ListState>,
    quote_depth: u8,
    pending_marker: Option<String>,
    /// Source range of the innermost open container that starts blocks
    /// (paragraph, heading, item).
    container_src: Vec<Range<usize>>,
    in_table: bool,
}

impl Builder {
    fn style(&self) -> InlineStyle {
        self.style_stack.last().copied().unwrap_or_default()
    }

    fn push_style(&mut self, f: impl FnOnce(&mut InlineStyle)) {
        let mut s = self.style();
        f(&mut s);
        self.style_stack.push(s);
    }

    fn start_block(&mut self, kind: BlockKind, src: Range<usize>) {
        self.finish_block();
        self.open = Some(ParsedBlock {
            kind,
            src,
            list_depth: self.lists.len() as u8,
            quote_depth: self.quote_depth,
            marker: self.pending_marker.take(),
            text: String::new(),
            spans: Vec::new(),
            inline_eqs: Vec::new(),
        });
    }

    /// Inline content outside a paragraph (tight list items, after a
    /// display equation) opens an implicit paragraph.
    fn ensure_block(&mut self) -> &mut ParsedBlock {
        if self.open.is_none() {
            let src = self.container_src.last().cloned().unwrap_or(0..0);
            self.start_block(BlockKind::Paragraph, src);
        }
        self.open.as_mut().unwrap()
    }

    fn finish_block(&mut self) {
        if let Some(mut b) = self.open.take() {
            let keep = match b.kind {
                BlockKind::Paragraph | BlockKind::Heading(_) => {
                    // Text after a display equation starts with the soft
                    // break that preceded it; drop leading whitespace.
                    let lead = b.text.len() - b.text.trim_start().len();
                    if lead > 0 {
                        b.text.drain(..lead);
                        for s in &mut b.spans {
                            s.range = s.range.start.saturating_sub(lead)
                                ..s.range.end.saturating_sub(lead);
                        }
                        for e in &mut b.inline_eqs {
                            e.0 -= lead;
                        }
                    }
                    // Trim trailing whitespace from soft breaks.
                    let trimmed = b.text.trim_end().len();
                    b.text.truncate(trimmed);
                    for s in &mut b.spans {
                        s.range.end = s.range.end.min(trimmed);
                    }
                    b.spans.retain(|s| s.range.start < s.range.end);
                    !b.text.is_empty()
                }
                BlockKind::Code => {
                    while b.text.ends_with('\n') {
                        b.text.pop();
                    }
                    for s in &mut b.spans {
                        s.range.end = s.range.end.min(b.text.len());
                    }
                    true
                }
                _ => true,
            };
            if keep {
                self.doc.blocks.push(b);
            } else if b.marker.is_some() {
                // Keep a marker for an item whose first block was empty.
                self.pending_marker = b.marker;
            }
        }
    }

    fn push_text(&mut self, text: &str) {
        let style = self.style();
        let b = self.ensure_block();
        let start = b.text.len();
        b.text.push_str(text);
        b.spans.push(Span {
            range: start..b.text.len(),
            style,
        });
    }
}

pub fn parse(source: &str) -> ParsedDoc {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_MATH);
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);

    let mut b = Builder {
        doc: ParsedDoc::default(),
        open: None,
        style_stack: Vec::new(),
        lists: Vec::new(),
        quote_depth: 0,
        pending_marker: None,
        container_src: Vec::new(),
        in_table: false,
    };

    for (event, range) in Parser::new_ext(source, opts).into_offset_iter() {
        match event {
            Event::Start(tag) => match tag {
                Tag::Paragraph => {
                    b.container_src.push(range.clone());
                    b.start_block(BlockKind::Paragraph, range);
                }
                Tag::Heading { level, .. } => {
                    let l = match level {
                        HeadingLevel::H1 => 1,
                        HeadingLevel::H2 => 2,
                        HeadingLevel::H3 => 3,
                        HeadingLevel::H4 => 4,
                        HeadingLevel::H5 => 5,
                        HeadingLevel::H6 => 6,
                    };
                    b.container_src.push(range.clone());
                    b.start_block(BlockKind::Heading(l), range);
                }
                Tag::CodeBlock(kind) => {
                    let _ = matches!(kind, CodeBlockKind::Fenced(_));
                    b.container_src.push(range.clone());
                    b.start_block(BlockKind::Code, range);
                    b.push_style(|s| s.code = true);
                }
                Tag::BlockQuote(_) => {
                    b.finish_block();
                    b.quote_depth += 1;
                }
                Tag::List(start) => {
                    b.finish_block();
                    b.lists.push(ListState { next: start });
                }
                Tag::Item => {
                    b.finish_block();
                    let marker = match b.lists.last_mut() {
                        Some(ListState { next: Some(n) }) => {
                            let m = format!("{n}.");
                            *n += 1;
                            m
                        }
                        _ => "•".to_string(),
                    };
                    b.pending_marker = Some(marker);
                    b.container_src.push(range);
                }
                Tag::Table(_) => {
                    b.finish_block();
                    b.in_table = true;
                }
                Tag::TableHead | Tag::TableRow => {
                    b.container_src.push(range.clone());
                    b.start_block(BlockKind::Paragraph, range);
                    if matches!(tag, Tag::TableHead) {
                        b.push_style(|s| s.bold = true);
                    }
                }
                Tag::TableCell => {
                    if let Some(open) = &b.open {
                        if !open.text.is_empty() {
                            b.push_text("   │   ");
                        }
                    }
                }
                Tag::Emphasis => b.push_style(|s| s.italic = true),
                Tag::Strong => b.push_style(|s| s.bold = true),
                Tag::Strikethrough => b.push_style(|s| s.strike = true),
                Tag::Link { .. } => b.push_style(|s| s.link = true),
                Tag::Image { .. } => b.push_style(|s| s.italic = true),
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph | TagEnd::Heading(_) => {
                    b.finish_block();
                    b.container_src.pop();
                }
                TagEnd::CodeBlock => {
                    b.style_stack.pop();
                    b.finish_block();
                    b.container_src.pop();
                }
                TagEnd::BlockQuote(_) => {
                    b.finish_block();
                    b.quote_depth = b.quote_depth.saturating_sub(1);
                }
                TagEnd::List(_) => {
                    b.finish_block();
                    b.lists.pop();
                }
                TagEnd::Item => {
                    b.finish_block();
                    b.container_src.pop();
                    b.pending_marker = None;
                }
                TagEnd::Table => {
                    b.finish_block();
                    b.in_table = false;
                }
                TagEnd::TableHead | TagEnd::TableRow => {
                    if matches!(tag, TagEnd::TableHead) {
                        b.style_stack.pop();
                    }
                    b.finish_block();
                    b.container_src.pop();
                }
                TagEnd::Emphasis
                | TagEnd::Strong
                | TagEnd::Strikethrough
                | TagEnd::Link
                | TagEnd::Image => {
                    b.style_stack.pop();
                }
                _ => {}
            },
            Event::Text(t) => b.push_text(&t),
            Event::Code(t) => {
                b.push_style(|s| s.code = true);
                b.push_text(&t);
                b.style_stack.pop();
            }
            Event::InlineMath(latex) => {
                let id = b.doc.equations.len();
                b.doc.equations.push(ParsedEquation {
                    latex: latex.to_string(),
                    display: false,
                    src: range,
                });
                let block = b.ensure_block();
                let at = block.text.len();
                block.text.push(OBJECT_REPLACEMENT);
                block.inline_eqs.push((at, id));
            }
            Event::DisplayMath(latex) => {
                let id = b.doc.equations.len();
                b.doc.equations.push(ParsedEquation {
                    latex: latex.to_string(),
                    display: true,
                    src: range.clone(),
                });
                // A display equation interrupts the paragraph around it. The
                // text after it continues as a new block with the same source.
                let src = b.container_src.last().cloned().unwrap_or(range);
                let marker = b
                    .open
                    .as_mut()
                    .and_then(|o| o.marker.take())
                    .or(b.pending_marker.take());
                b.finish_block();
                b.pending_marker = marker;
                b.start_block(BlockKind::DisplayMath(id), src);
                b.finish_block();
            }
            Event::SoftBreak => b.push_text(" "),
            Event::HardBreak => b.push_text("\n"),
            Event::Rule => {
                b.finish_block();
                b.start_block(BlockKind::Rule, range);
                b.finish_block();
            }
            Event::TaskListMarker(done) => b.push_text(if done { "☑ " } else { "☐ " }),
            Event::Html(t) | Event::InlineHtml(t) => {
                // Shown as written; a reader can't run HTML anyway.
                if !t.trim().is_empty() && b.open.is_some() {
                    b.push_text(&t);
                }
            }
            Event::FootnoteReference(t) => b.push_text(&format!("[{t}]")),
        }
    }
    b.finish_block();
    b.doc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_paragraph_around_display_math() {
        let md = "Before $x$ text\n$$\\int f$$\nafter.";
        let d = parse(md);
        assert_eq!(d.equations.len(), 2);
        let kinds: Vec<_> = d.blocks.iter().map(|b| b.kind.clone()).collect();
        assert_eq!(
            kinds,
            vec![
                BlockKind::Paragraph,
                BlockKind::DisplayMath(1),
                BlockKind::Paragraph
            ]
        );
        assert_eq!(d.blocks[0].inline_eqs.len(), 1);
        assert_eq!(&md[d.equations[0].src.clone()], "$x$");
        assert_eq!(d.equations[1].latex, "\\int f");
        assert_eq!(d.blocks[2].text, "after.");
        // Both halves point back at the whole paragraph.
        assert_eq!(d.blocks[0].src, d.blocks[2].src);
    }

    #[test]
    fn lists_headings_and_partial_input() {
        // No preamble, unfinished last line: still parses.
        let md = "# Title\n\n- one $a$\n- two\n\n1. first\n2. second\n\nunfinished $\\frac{1}{2";
        let d = parse(md);
        assert_eq!(d.blocks[0].kind, BlockKind::Heading(1));
        assert_eq!(d.blocks[1].marker.as_deref(), Some("•"));
        assert_eq!(d.blocks[3].marker.as_deref(), Some("1."));
        assert_eq!(d.blocks[4].marker.as_deref(), Some("2."));
        assert!(d.blocks.last().unwrap().text.starts_with("unfinished"));
    }
}
