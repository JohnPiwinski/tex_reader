//! Colours for the page. Text colours are stored in Parley layouts as roles
//! (see `layout::Brush`), not as RGBA, so switching theme needs no
//! re-shaping or re-breaking: the renderer just maps roles to colours.

use crate::layout::{Brush, CODE_COLOR, ERROR_COLOR, LINK_COLOR, MARKER_COLOR};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub dark: bool,
    pub background: [u8; 4],
    pub text: [u8; 4],
    pub link: [u8; 4],
    pub code: [u8; 4],
    pub error: [u8; 4],
    pub marker: [u8; 4],
    pub code_background: [u8; 4],
    pub quote_bar: [u8; 4],
    pub rule: [u8; 4],
    /// Background of selected blocks.
    pub selection: [u8; 4],
}

impl Theme {
    pub const LIGHT: Theme = Theme {
        dark: false,
        background: [0xfb, 0xfa, 0xf7, 0xff],
        text: [0x1c, 0x1c, 0x1e, 0xff],
        link: [0x1f, 0x5f, 0xbf, 0xff],
        code: [0x3a, 0x3a, 0x3c, 0xff],
        error: [0xb0, 0x20, 0x20, 0xff],
        marker: [0x55, 0x55, 0x5a, 0xff],
        code_background: [0xee, 0xed, 0xea, 0xff],
        quote_bar: [0xc8, 0xc6, 0xc0, 0xff],
        rule: [0xd0, 0xce, 0xc8, 0xff],
        selection: [0xcf, 0xe0, 0xfa, 0xff],
    };

    /// Not pure black or white: easier on the eyes for long reading.
    pub const DARK: Theme = Theme {
        dark: true,
        background: [0x17, 0x17, 0x1a, 0xff],
        text: [0xe4, 0xe2, 0xdc, 0xff],
        link: [0x86, 0xb4, 0xff, 0xff],
        code: [0xcf, 0xcb, 0xc2, 0xff],
        error: [0xff, 0x80, 0x76, 0xff],
        marker: [0xa0, 0x9d, 0x96, 0xff],
        code_background: [0x24, 0x24, 0x28, 0xff],
        quote_bar: [0x4c, 0x4a, 0x46, 0xff],
        rule: [0x3e, 0x3d, 0x3a, 0xff],
        selection: [0x1f, 0x33, 0x55, 0xff],
    };

    pub fn ink(&self, brush: Brush) -> [u8; 4] {
        match brush {
            LINK_COLOR => self.link,
            CODE_COLOR => self.code,
            ERROR_COLOR => self.error,
            MARKER_COLOR => self.marker,
            _ => self.text,
        }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Theme::LIGHT
    }
}

/// Equations are typeset once, in the light theme's text colour. For another
/// theme, repaint the pixels of that colour (anti-aliased edges included) in
/// the theme's text colour, keeping coverage. Colours set inside the LaTeX
/// (`\color{red}`) stay as they are.
pub fn recolor_math(pix: &mut tiny_skia::Pixmap, theme: &Theme) {
    if !theme.dark {
        return;
    }
    let base = Theme::LIGHT.text;
    let to = theme.text;
    for px in pix.data_mut().chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a == 0 {
            continue;
        }
        // Un-premultiply and compare with the base colour.
        let near = (0..3).all(|i| {
            let c = (px[i] as u32 * 255 + a / 2) / a;
            (c as i32 - base[i] as i32).abs() <= 24
        });
        if near {
            for i in 0..3 {
                px[i] = ((to[i] as u32 * a + 127) / 255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recolors_only_the_default_math_colour() {
        let mut p = tiny_skia::Pixmap::new(3, 1).unwrap();
        let d = p.data_mut();
        // Opaque base colour, half-covered base colour (premultiplied), red.
        d[0..4].copy_from_slice(&[0x1c, 0x1c, 0x1e, 0xff]);
        d[4..8].copy_from_slice(&[0x0e, 0x0e, 0x0f, 0x80]);
        d[8..12].copy_from_slice(&[0xff, 0x00, 0x00, 0xff]);
        recolor_math(&mut p, &Theme::DARK);
        let d = p.data();
        assert_eq!(&d[0..4], &[0xe4, 0xe2, 0xdc, 0xff]);
        assert_eq!(d[7], 0x80);
        assert!(d[4] > 0x60, "half-covered pixel is light now");
        assert_eq!(&d[8..12], &[0xff, 0x00, 0x00, 0xff]);
    }
}
