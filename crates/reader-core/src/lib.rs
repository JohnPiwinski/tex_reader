//! Layout core of the Markdown + LaTeX math reader.
//!
//! - [`markdown`]: Markdown with `$...$` / `$$...$$` math into blocks with
//!   source ranges.
//! - [`math`]: LaTeX -> Typst (MiTeX) -> one vector frame per equation.
//! - [`layout`]: Parley paragraphs with equations as inline boxes; zoom
//!   re-breaks lines without reshaping or re-typesetting.
//! - [`render`]: draws the visible part with tiny-skia.

pub mod fonts;
pub mod layout;
pub mod markdown;
pub mod math;
pub mod plain;
pub mod render;
pub mod theme;
pub mod world;

pub use layout::{Document, Engine, Hit, HitKind, OutlineEntry};
pub use render::{Renderer, Viewport};
pub use theme::Theme;
