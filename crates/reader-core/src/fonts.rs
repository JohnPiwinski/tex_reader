//! Fonts embedded in the binary. Text and math both use New Computer Modern so
//! that inline equations match the surrounding text; code uses DejaVu Sans Mono.
//! Embedding means the app never depends on Android's system fonts.

use std::sync::OnceLock;

/// Family names used by the text layout.
pub const TEXT_FAMILY: &str = "New Computer Modern";
pub const MATH_FAMILY: &str = "New Computer Modern Math";
pub const MONO_FAMILY: &str = "DejaVu Sans Mono";

/// The font files we keep, out of everything `typst-assets` bundles.
pub fn all() -> &'static [&'static [u8]] {
    static FONTS: OnceLock<Vec<&'static [u8]>> = OnceLock::new();
    FONTS.get_or_init(|| {
        typst_assets::fonts()
            .filter(|data| {
                let Ok(face) = ttf_parser::Face::parse(data, 0) else {
                    return false;
                };
                let family: String = family_name(&face)
                    .unwrap_or_default()
                    .to_lowercase()
                    .replace(' ', "");
                // Keep New Computer Modern (text + math) and DejaVu Sans Mono
                // regular/bold. Skip Libertinus and the oblique mono faces.
                family.starts_with("newcomputermodern")
                    || (family.starts_with("dejavusansmono") && !face.is_italic())
            })
            .collect()
    })
}

fn family_name(face: &ttf_parser::Face) -> Option<String> {
    face.names()
        .into_iter()
        .filter(|n| {
            n.name_id == ttf_parser::name_id::TYPOGRAPHIC_FAMILY
                || n.name_id == ttf_parser::name_id::FAMILY
        })
        .filter_map(|n| n.to_string())
        .last()
}
