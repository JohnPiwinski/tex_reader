//! Measure open, zoom relayout and drawing on a sample chapter.
//!
//!   cargo run --release --example bench -- [file.md] [repeat] [out_dir]
//!
//! Simulates a phone screen of 1080 x 2400 pixels at a device pixel ratio
//! of 2.75 and a pinch from 100% to 200% in 30 steps.
use std::time::Instant;

use reader_core::{Document, Engine, Renderer, Viewport};

const SCREEN_W: u32 = 1080;
const SCREEN_H: u32 = 2400;
const DPR: f32 = 2.75;

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let path = args
        .get(1)
        .cloned()
        .unwrap_or("../../samples/chapter.md".into());
    let repeat: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(6);
    let out_dir = args.get(3).cloned();
    let one = std::fs::read_to_string(&path).expect("read sample");
    let src = (0..repeat)
        .map(|_| one.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");

    let width_at =
        |zoom: f32| SCREEN_W as f32 / (zoom * DPR) - 2.0 * reader_core::layout::PAGE_PADDING;

    let t = Instant::now();
    let mut engine = Engine::new();
    let engine_ms = ms(t);
    let t = Instant::now();
    let mut doc = Document::new(&mut engine, src.clone(), width_at(1.0));
    let open_ms = ms(t);
    let tm = doc.timings;
    println!(
        "document: {} KB of Markdown, {} blocks, {} equations ({} failed)",
        src.len() / 1024,
        doc.blocks.len(),
        tm.equations,
        tm.failed_equations
    );
    println!(
        "engine (fonts) {engine_ms:.1} ms; open {open_ms:.1} ms = parse {:.1} + typeset {:.1} + shape {:.1} + first line breaking",
        tm.parse_ms, tm.typeset_ms, tm.shape_ms
    );

    // Full relayout of the whole chapter at a new width, for comparison.
    let mut samples = Vec::new();
    for z in [1.1f32, 1.5, 2.0, 0.8, 1.0] {
        let t = Instant::now();
        doc.relayout_all(width_at(z));
        samples.push(ms(t));
    }
    println!(
        "re-break whole document at a new width: {:.2} ms (median of 5)",
        median(&mut samples)
    );

    // Pinch: lazy relayout of the visible window only, plus one frame.
    let mut renderer = Renderer::new();
    let mut canvas = tiny_skia::Pixmap::new(SCREEN_W, SCREEN_H).unwrap();
    doc.relayout_all(width_at(1.0));
    let mut scroll = doc.top_of(doc.blocks.len() / 3); // somewhere in the middle
    let mut zoom = 1.0f32;
    let steps = 30;
    let (mut relayout, mut draw) = (Vec::new(), Vec::new());
    for k in 1..=steps {
        let new_zoom = 1.0 + k as f32 / steps as f32;
        let ppu_old = zoom * DPR;
        let view_h_old = SCREEN_H as f32 / ppu_old;
        let anchor_screen = SCREEN_H as f32 / 2.0;
        let anchor_y = scroll + anchor_screen / ppu_old;
        let t = Instant::now();
        let new_anchor = doc.set_width(width_at(new_zoom), scroll..scroll + view_h_old, anchor_y);
        relayout.push(ms(t));
        zoom = new_zoom;
        scroll = new_anchor - anchor_screen / (zoom * DPR);
        let t = Instant::now();
        renderer.render(
            &doc,
            &mut canvas,
            Viewport {
                scroll_y: scroll,
                px_per_unit: zoom * DPR,
                interactive: true,
            },
        );
        draw.push(ms(t));
        if std::env::var("BENCH_DEBUG").is_ok() {
            eprintln!(
                "frame {k}: {:.1} ms {:?} scroll {scroll}",
                draw.last().unwrap(),
                renderer.stats
            );
        }
    }
    let stats = renderer.stats;
    println!(
        "pinch 100% -> 200% in {steps} steps: relayout of visible blocks {:.2} ms median, {:.2} ms max",
        median(&mut relayout.clone()),
        relayout.iter().cloned().fold(0.0, f64::max)
    );
    println!(
        "  drawing each {SCREEN_W}x{SCREEN_H} frame during the pinch (CPU, tiny-skia): {:.1} ms median, {:.1} ms max; last frame {} blocks, {} glyphs, {} equations",
        median(&mut draw.clone()),
        draw.iter().cloned().fold(0.0, f64::max),
        stats.blocks_drawn,
        stats.glyphs_drawn,
        stats.equations_drawn
    );
    println!(
        "  stale blocks left after the pinch: {}",
        doc.stale_blocks()
    );
    let t = Instant::now();
    let mut rounds = 0;
    while doc.stale_blocks() > 0 {
        doc.catch_up(20, scroll + 1.0);
        rounds += 1;
    }
    println!(
        "  catching up the rest in chunks of 20 blocks: {:.2} ms total over {rounds} idle frames",
        ms(t)
    );

    // Scrolling at a fixed zoom: frames with warm caches.
    let mut scroll_frames = Vec::new();
    for k in 0..30 {
        let t = Instant::now();
        renderer.render(
            &doc,
            &mut canvas,
            Viewport {
                scroll_y: scroll + k as f32 * 20.0,
                px_per_unit: zoom * DPR,
                interactive: false,
            },
        );
        scroll_frames.push(ms(t));
        if std::env::var("BENCH_DEBUG").is_ok() && k < 3 {
            eprintln!(
                "scroll frame {k}: {:.1} ms {:?} scroll {scroll} of {}",
                scroll_frames.last().unwrap(),
                renderer.stats,
                doc.total_height
            );
        }
    }
    println!(
        "scrolling at 200%: {:.1} ms per frame median",
        median(&mut scroll_frames)
    );

    if let Some(dir) = out_dir {
        std::fs::create_dir_all(&dir).unwrap();
        for (name, z, block) in [
            ("zoom100.png", 1.0f32, 0usize),
            ("zoom180.png", 1.8, 0),
            ("zoom140-mid.png", 1.4, 12),
        ] {
            doc.relayout_all(width_at(z));
            let y = doc.top_of(block.min(doc.blocks.len() - 1)) - 6.0;
            renderer.render(
                &doc,
                &mut canvas,
                Viewport {
                    scroll_y: y.max(0.0),
                    px_per_unit: z * DPR,
                    interactive: false,
                },
            );
            canvas.save_png(format!("{dir}/{name}")).unwrap();
        }
        println!("screenshots in {dir}");
    }
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}
