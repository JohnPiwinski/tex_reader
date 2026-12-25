//! Render every equation from stdin into one PNG (dev check of the prelude).
fn main() {
    let out = std::env::args().nth(1).unwrap_or("/tmp/eqsheet.png".into());
    let lines: Vec<String> = std::io::stdin()
        .lines()
        .map(|l| l.unwrap())
        .filter(|l| !l.trim().is_empty())
        .collect();
    let reqs: Vec<_> = lines
        .iter()
        .map(|l| reader_core::math::EqRequest {
            latex: l,
            display: true,
        })
        .collect();
    let r = reader_core::math::typeset_all(&reqs);
    let scale = 2.0f32;
    let pix: Vec<_> = r
        .iter()
        .filter_map(|b| b.as_ref().ok())
        .map(|b| {
            typst_render::render(
                &b.page,
                &typst_render::RenderOptions {
                    pixel_per_pt: typst::utils::Scalar::new(scale as f64),
                    render_bleed: false,
                },
            )
        })
        .collect();
    let w = pix.iter().map(|p| p.width()).max().unwrap() + 20;
    let h: u32 = pix.iter().map(|p| p.height() + 16).sum();
    let mut c = tiny_skia::Pixmap::new(w, h).unwrap();
    c.fill(tiny_skia::Color::WHITE);
    let mut y = 8;
    for p in &pix {
        c.draw_pixmap(
            10,
            y,
            p.as_ref(),
            &Default::default(),
            tiny_skia::Transform::identity(),
            None,
        );
        y += p.height() as i32 + 16;
    }
    c.save_png(&out).unwrap();
}
