//! Equations: LaTeX -> Typst math (MiTeX) -> one vector frame per equation.
//!
//! All equations of a document are typeset in a single Typst compile, one per
//! page, at the reference font size. The frames are kept for the life of the
//! document; zooming never touches Typst again, it only scales these frames.

use std::ops::Range;

use typst::WorldExt;
use typst::layout::{Abs, Frame, FrameItem, Point};
use typst_layout::{Page, PagedDocument};

use crate::world::MathWorld;

/// Reference font size, in Typst points. One point is one layout unit, so
/// text (Parley) and math (Typst) share a coordinate system.
pub const REF_SIZE: f32 = 16.0;

const PRELUDE: &str = include_str!("prelude.typ");

/// Size of the invisible marker glyph appended after inline equations.
const MARK_SIZE_PT: f64 = 0.01;
const BASELINE_MARK: &str = "#text(fill: rgb(0, 0, 0, 0), size: 0.01pt)[x]";

/// A typeset equation, in layout units (= Typst points at the reference size).
#[derive(Clone)]
pub struct EqBox {
    pub page: Page,
    pub width: f32,
    pub height: f32,
    /// Distance from the top of the box to the math baseline.
    pub baseline: f32,
}

/// Convert LaTeX math to Typst math source.
pub fn latex_to_typst(latex: &str) -> Result<String, String> {
    let latex = rewrite_missing_commands(latex);
    let out = mitex::convert_math(&latex, None)?;
    Ok(fix_symbol_names(&out))
}

/// Commands MiTeX doesn't know, rewritten into ones it does. (MiTeX accepts a
/// custom command table, but its converter ignores it and only the parser
/// uses it, so rewriting the input is the reliable way.)
fn rewrite_missing_commands(latex: &str) -> std::borrow::Cow<'_, str> {
    const MAP: &[(&str, &str)] = &[
        ("varprojlim", r"\underset{\longleftarrow}{\lim}"),
        ("varinjlim", r"\underset{\longrightarrow}{\lim}"),
        ("varliminf", r"\underline{\lim}"),
        ("varlimsup", r"\overline{\lim}"),
        ("coloneqq", r"\mathrel{:=}"),
        ("eqqcolon", r"\mathrel{=:}"),
    ];
    if !MAP.iter().any(|(k, _)| latex.contains(k)) {
        return latex.into();
    }
    let mut out = String::with_capacity(latex.len() + 16);
    let mut rest = latex;
    while let Some(pos) = rest.find('\\') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 1..];
        let name_len = after.bytes().take_while(u8::is_ascii_alphabetic).count();
        let name = &after[..name_len];
        match MAP.iter().find(|(k, _)| *k == name) {
            Some((_, v)) => out.push_str(v),
            None => {
                out.push('\\');
                out.push_str(name);
            }
        }
        rest = &after[name_len..];
        if name_len == 0 {
            // A lone backslash or an escaped symbol: keep the next char.
            if let Some(c) = rest.chars().next() {
                out.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    out.push_str(rest);
    out.into()
}

/// MiTeX 0.2.4 targets an older Typst symbol table. A few names were renamed
/// since; replace them with the Unicode characters themselves, which every
/// Typst version accepts. Only touches math (not text inside `#f[...]`).
fn fix_symbol_names(src: &str) -> String {
    const MAP: &[(&str, &str)] = &[
        ("angle.l", "⟨"),
        ("angle.r", "⟩"),
        ("arrow.l.dash", "⇠"),
        ("arrow.r.dash", "⇢"),
        ("ast.circle", "⊛"),
        ("bracket.l.double", "⟦"),
        ("bracket.r.double", "⟧"),
        ("circle.nested", "⊚"),
        ("dash.circle", "⊝"),
        ("diff", "∂"),
        ("dot.circle", "⊙"),
        ("dot.circle.big", "⨀"),
        ("minus.circle", "⊖"),
        ("plus.circle", "⊕"),
        ("plus.circle.big", "⨁"),
        ("times.circle", "⊗"),
        ("times.circle.big", "⨂"),
        ("planck.reduce", "ħ"),
        ("sect", "∩"),
        ("sect.big", "⋂"),
        ("sect.double", "⋒"),
        ("sect.sq", "⊓"),
        ("ohm.inv", "℧"),
        // `set` is a Typst keyword, so \set{...} needs another name.
        ("set", "mitexset"),
    ];
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut depth = 0usize; // inside #f[ ... ] text content
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'\\' && i + 1 < bytes.len() {
            // Escaped character: copy both (handles multi-byte next char).
            let next_len = src[i + 1..].chars().next().map_or(1, char::len_utf8);
            out.push_str(&src[i..i + 1 + next_len]);
            i += 1 + next_len;
            continue;
        }
        if c == b'[' {
            depth += 1;
        } else if c == b']' {
            depth = depth.saturating_sub(1);
        }
        let starts_ident = c.is_ascii_alphabetic()
            && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'.'));
        if starts_ident && depth == 0 {
            let mut j = i;
            while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'.') {
                j += 1;
            }
            // Don't swallow a trailing dot.
            let mut end = j;
            while end > i && bytes[end - 1] == b'.' {
                end -= 1;
            }
            let word = &src[i..end];
            match MAP.iter().find(|(k, _)| *k == word) {
                Some((_, v)) => out.push_str(v),
                None => out.push_str(word),
            }
            i = end;
            continue;
        }
        let ch_len = src[i..].chars().next().map_or(1, char::len_utf8);
        out.push_str(&src[i..i + ch_len]);
        i += ch_len;
    }
    out
}

/// One equation to typeset.
pub struct EqRequest<'a> {
    pub latex: &'a str,
    pub display: bool,
}

/// Typeset many equations in one Typst compile. Equations that fail (in
/// MiTeX or in Typst) get `Err(message)`; the rest still typeset.
pub fn typeset_all(reqs: &[EqRequest]) -> Vec<Result<EqBox, String>> {
    let mut results: Vec<Option<Result<EqBox, String>>> = vec![None; reqs.len()];
    let mut typst_src: Vec<Option<String>> = Vec::with_capacity(reqs.len());
    for (i, r) in reqs.iter().enumerate() {
        match latex_to_typst(r.latex) {
            Ok(s) => typst_src.push(Some(s)),
            Err(e) => {
                typst_src.push(None);
                results[i] = Some(Err(format!("LaTeX: {e}")));
            }
        }
    }

    // Compile; on errors, drop the equations they point at and retry. Each
    // round removes at least one equation, so this ends.
    for _round in 0..8 {
        let live: Vec<usize> = (0..reqs.len()).filter(|&i| results[i].is_none()).collect();
        if live.is_empty() {
            break;
        }
        let (source, ranges) = build_source(reqs, &typst_src, &live);
        let world = MathWorld::new(source);
        match typst::compile::<PagedDocument>(&world).output {
            Ok(doc) => {
                for (k, &i) in live.iter().enumerate() {
                    results[i] = Some(match doc.pages().get(k) {
                        Some(page) => Ok(eq_box(page.clone())),
                        None => Err("missing page".into()),
                    });
                }
                break;
            }
            Err(errors) => {
                let mut blamed = false;
                for err in errors.iter() {
                    let Some(range) = world.range(err.span) else {
                        continue;
                    };
                    if let Some(k) = ranges
                        .iter()
                        .position(|r| r.start <= range.start && range.end <= r.end)
                    {
                        let i = live[k];
                        if results[i].is_none() {
                            results[i] = Some(Err(format!("Typst: {}", err.message)));
                            blamed = true;
                        }
                    }
                }
                if !blamed {
                    // An error we can't pin on one equation (e.g. in the
                    // prelude). Fall back to compiling each one alone.
                    for &i in &live {
                        results[i] = Some(typeset_one(&reqs[i], typst_src[i].as_deref().unwrap()));
                    }
                    break;
                }
            }
        }
    }
    results
        .into_iter()
        .map(|r| r.unwrap_or_else(|| Err("not typeset".into())))
        .collect()
}

fn typeset_one(req: &EqRequest, typst: &str) -> Result<EqBox, String> {
    let (source, _) = build_source(std::slice::from_ref(req), &[Some(typst.to_owned())], &[0]);
    let world = MathWorld::new(source);
    match typst::compile::<PagedDocument>(&world).output {
        Ok(doc) => doc
            .pages()
            .first()
            .cloned()
            .map(eq_box)
            .ok_or_else(|| "missing page".into()),
        Err(e) => Err(format!(
            "Typst: {}",
            e.first().map(|d| d.message.as_str()).unwrap_or("error")
        )),
    }
}

/// The generated document: prelude, then one page per live equation.
/// Returns the byte range of each equation in the source.
fn build_source(
    reqs: &[EqRequest],
    typst: &[Option<String>],
    live: &[usize],
) -> (String, Vec<Range<usize>>) {
    let mut s = String::new();
    s.push_str("#set page(width: auto, height: auto, margin: 0pt, fill: none)\n");
    s.push_str(&format!(
        "#set text(font: \"New Computer Modern\", size: {REF_SIZE}pt, top-edge: \"bounds\", bottom-edge: \"bounds\", fill: rgb(\"#1c1c1e\"))\n"
    ));
    s.push_str("#show math.equation: set text(font: \"New Computer Modern Math\")\n");
    s.push_str("#set par(spacing: 0pt)\n");
    s.push_str(PRELUDE);
    s.push('\n');
    let mut ranges = Vec::with_capacity(live.len());
    for (k, &i) in live.iter().enumerate() {
        if k > 0 {
            s.push_str("#pagebreak()\n");
        }
        let start = s.len();
        let body = typst[i].as_deref().unwrap_or("");
        if reqs[i].display {
            s.push_str("$ ");
            s.push_str(body);
            s.push_str(" $");
        } else {
            s.push('$');
            s.push_str(body);
            s.push('$');
            // An invisible, tiny glyph on the same line marks the baseline.
            s.push_str(BASELINE_MARK);
        }
        ranges.push(start..s.len());
        s.push('\n');
    }
    (s, ranges)
}

fn eq_box(page: Page) -> EqBox {
    let size = page.frame.size();
    let baseline = find_mark(&page.frame, Point::zero()).unwrap_or(size.y);
    EqBox {
        width: size.x.to_pt() as f32,
        height: size.y.to_pt() as f32,
        baseline: baseline.to_pt() as f32,
        page,
    }
}

/// Find the baseline marker glyph. Typst may or may not wrap the line in a
/// group, so search nested frames, adding up offsets.
fn find_mark(frame: &Frame, offset: Point) -> Option<Abs> {
    for (pos, item) in frame.items() {
        match item {
            FrameItem::Group(g) => {
                if let Some(y) = find_mark(&g.frame, offset + *pos) {
                    return Some(y);
                }
            }
            FrameItem::Text(t) if (t.size.to_pt() - MARK_SIZE_PT).abs() < 1e-6 => {
                return Some(offset.y + pos.y);
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renames_old_symbols_only_in_math() {
        assert_eq!(fix_symbol_names("angle.l  x  angle.r "), "⟨  x  ⟩ ");
        assert_eq!(
            fix_symbol_names("#textmath[diff]; diff "),
            "#textmath[diff]; ∂ "
        );
        assert_eq!(fix_symbol_names("sect.big _(i )"), "⋂ _(i )");
        assert_eq!(fix_symbol_names("\\[3 \\] sect"), "\\[3 \\] ∩");
    }

    #[test]
    fn baselines_of_simple_and_nested_equations() {
        let reqs = [
            EqRequest {
                latex: "H_n",
                display: false,
            },
            EqRequest {
                latex: "x",
                display: false,
            },
            EqRequest {
                latex: r"\frac{a}{b}",
                display: false,
            },
        ];
        let r: Vec<EqBox> = typeset_all(&reqs).into_iter().map(Result::unwrap).collect();
        // H_n has a subscript below the baseline; x sits on it.
        assert!(
            r[0].baseline < r[0].height - 2.0,
            "H_n baseline {} of {}",
            r[0].baseline,
            r[0].height
        );
        assert!((r[1].baseline - r[1].height).abs() < 1.0);
        // A fraction's baseline is near its middle (the math axis).
        assert!(r[2].baseline > 0.3 * r[2].height && r[2].baseline < 0.8 * r[2].height);
    }
}
