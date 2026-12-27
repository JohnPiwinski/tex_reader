//! Desktop and iOS entry point.
//!
//! On iOS this is the app's executable: it opens the bundled sample chapter.
//!
//!   tex-reader [file.md]                 open a window (winit)
//!   tex-reader --headless OUT [file.md]  no window: drive the real UI with
//!                                        scripted input and save screenshots
//!
//! Desktop controls: drag or wheel to scroll, Ctrl+wheel / + / - / 0 to zoom,
//! click text or an equation to see its source, long-press to select blocks
//! (Ctrl+C copies them). Trackpad pinch works where winit reports it.

// On Android the app is the library's `android_main`; this binary is unused.
#![cfg_attr(any(target_os = "ios", target_os = "android"), allow(unused_imports, dead_code))]

use std::cell::RefCell;
use std::rc::Rc;

use reader_app::{AppWindow, Reader, SAMPLE, connect, tick_ui};
use slint::ComponentHandle;

fn load(path: Option<&String>, last_file: bool) -> (String, String) {
    match path {
        Some(p) => {
            let text = std::fs::read_to_string(p).unwrap_or_else(|e| panic!("can't read {p}: {e}"));
            let title = std::path::Path::new(p)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            (text, title)
        }
        None if last_file => reader_app::initial_document(),
        None => (SAMPLE.to_string(), reader_app::SAMPLE_TITLE.into()),
    }
}

#[cfg(target_os = "android")]
fn main() {}

#[cfg(not(target_os = "android"))]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    if args.first().map(String::as_str) == Some("--headless") {
        let out = args.get(1).cloned().unwrap_or_else(|| "screenshots".into());
        let (text, title) = load(args.get(2), false);
        // Keep the runner's "last file" away from the real one.
        let state = std::env::temp_dir().join(format!("tex-reader-headless-{}", std::process::id()));
        // SAFETY: single-threaded at this point.
        unsafe { std::env::set_var("XDG_CONFIG_HOME", &state) };
        headless::run(&out, text, &title);
        return;
    }
    let (text, title) = load(args.first(), true);
    reader_app::run(text, &title).expect("run app");
}

#[cfg(not(any(target_os = "ios", target_os = "android")))]
mod headless {
    use super::*;
    use slint::Model;
    use slint::platform::software_renderer::{
        MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType,
    };
    use slint::platform::{Platform, PointerEventButton, WindowAdapter, WindowEvent};
    use slint::{LogicalPosition, PhysicalSize};

    struct Headless(Rc<MinimalSoftwareWindow>);

    impl Platform for Headless {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
            Ok(self.0.clone())
        }
    }

    // A phone-sized window: 412 x 892 logical px at 2.625x (a common
    // Android density), i.e. 1081 x 2341 physical.
    const W: u32 = 1081;
    const H: u32 = 2341;
    const SCALE: f32 = 2.625;

    pub fn run(out: &str, text: String, title: &str) {
        std::fs::create_dir_all(out).unwrap();
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(Headless(window.clone()))).unwrap();
        window.dispatch_event(WindowEvent::ScaleFactorChanged {
            scale_factor: SCALE,
        });
        window.set_size(PhysicalSize::new(W, H));

        let ui = AppWindow::new().unwrap();
        ui.set_doc_title(title.into());
        ui.show().unwrap();
        // Lay the window out once so the page area has a size.
        render(&window);
        let reader = Rc::new(RefCell::new(Reader::new(
            text,
            (ui.get_page_width(), ui.get_page_height()),
            SCALE,
        )));
        let _timer = connect(&ui, reader.clone());
        let frame = |name: &str| {
            for _ in 0..3 {
                tick_ui(&ui, &reader, 0.016);
            }
            let img = render(&window);
            let path = format!("{out}/{name}.png");
            img.save_png(&path).unwrap();
            println!(
                "{path}: zoom {:.0}%, {}",
                reader.borrow().zoom * 100.0,
                ui.get_status_text()
            );
        };

        frame("1-open-100");

        // Pinch out to 180% around the middle of the page, as Slint's
        // gesture handler would report it.
        let cy = ui.get_page_height() / 2.0;
        ui.invoke_pinch_started(200.0, cy);
        for k in 1..=16 {
            ui.invoke_pinch_updated(1.0 + 0.05 * k as f32, 200.0, cy);
            tick_ui(&ui, &reader, 0.016);
        }
        ui.invoke_pinch_ended();
        frame("2-pinched-180");

        // Scroll down a bit with a drag, through real pointer events.
        let toolbar = 48.0;
        let press = |x: f32, y: f32| {
            window.dispatch_event(WindowEvent::PointerPressed {
                position: LogicalPosition::new(x, y),
                button: PointerEventButton::Left,
            });
        };
        let release = |x: f32, y: f32| {
            window.dispatch_event(WindowEvent::PointerReleased {
                position: LogicalPosition::new(x, y),
                button: PointerEventButton::Left,
            });
        };
        let mv = |x: f32, y: f32| {
            window.dispatch_event(WindowEvent::PointerMoved {
                position: LogicalPosition::new(x, y),
            });
        };
        press(200.0, 700.0);
        for k in 0..20 {
            mv(200.0, 700.0 - 30.0 * k as f32);
        }
        release(200.0, 130.0);
        reader.borrow_mut().pointer_down(0.0, 0.0); // stop any fling
        reader.borrow_mut().pointer_up(-1.0, -1.0);
        frame("3-scrolled");

        // Zoom back out with the toolbar button path and tap a display
        // equation: find one on screen and click its centre.
        ui.invoke_zoom_step(0.0);
        let target = {
            let r = reader.borrow();
            let d = &r.doc;
            (0..d.blocks.len()).find(|&i| {
                matches!(
                    d.blocks[i].kind,
                    reader_core::markdown::BlockKind::DisplayMath(_)
                ) && d.top_of(i) > r.scroll
            })
        };
        if let Some(i) = target {
            let (x, y) = {
                let mut r = reader.borrow_mut();
                r.scroll = (r.doc.top_of(i) - 120.0).max(0.0);
                let (ox, oy) = r.doc.content_origin(i);
                let w = r.doc.width;
                (
                    (ox + w / 2.0 - 40.0) * r.zoom,
                    (oy + 6.0 - r.scroll) * r.zoom,
                )
            };
            tick_ui(&ui, &reader, 0.016);
            press(x, y + toolbar);
            release(x, y + toolbar);
        }
        frame("4-tapped-equation");
        println!(
            "panel open: {}, context:\n{}",
            ui.get_panel_open(),
            ui.get_context_text()
        );

        // Dark mode through the toolbar button's function, panel closed,
        // zoomed in a little.
        ui.set_dark(false);
        ui.invoke_toggle_dark();
        ui.set_panel_open(false);
        {
            let mut r = reader.borrow_mut();
            let anchor = r.view.1 / 2.0;
            r.set_zoom(1.3, anchor);
        }
        frame("5-dark");

        // Table of contents as a sidebar: tap the ☰ button (light theme, 100%).
        ui.invoke_toggle_dark();
        ui.invoke_zoom_step(0.0);
        reader.borrow_mut().scroll = 0.0;
        let tap = |x: f32, y: f32| {
            press(x, y);
            release(x, y);
            std::thread::sleep(std::time::Duration::from_millis(300)); // slide-in animation
        };
        tap(26.0, 24.0);
        frame("6-toc-sidebar");

        // Tap "Chapter 4" in the list (header 48 + rule 1, then rows of 50
        // px for chapters and 40 px for the rest, taller for wrapped titles).
        let target = reader
            .borrow()
            .outline
            .iter()
            .position(|e| e.title.starts_with("Chapter 4"))
            .unwrap();
        let toc = ui.get_toc();
        let row_y: f32 = (0..target)
            .map(|i| {
                let e = toc.row_data(i).unwrap();
                (if e.level == 1 { 50.0 } else { 40.0f32 }).max(e.art_height + 10.0)
            })
            .sum();
        tap(120.0, toolbar + 49.0 + row_y + 25.0);
        let now = reader.borrow().current_section();
        println!(
            "tapped entry {target}; table of contents open: {}; reading section {:?}",
            ui.get_toc_open(),
            now
        );
        assert_eq!(now, Some(target), "jumping from the table of contents");
        frame("7-jumped-to-chapter-4");

        // Settings menu (⚙ is the fourth button from the right edge).
        tap(232.0, 24.0);
        frame("8-settings");
        println!("settings open: {}", ui.get_settings_open());

        // Full-screen table of contents, in dark mode.
        ui.set_settings_open(false);
        ui.set_toc_fullscreen(true);
        ui.invoke_toggle_dark();
        tap(26.0, 24.0);
        frame("9-toc-fullscreen-dark");

        // Select blocks: hold on the first paragraph past the long-press
        // delay, drag down, let go.
        ui.set_toc_open(false);
        ui.set_toc_fullscreen(false);
        ui.invoke_toggle_dark();
        std::thread::sleep(std::time::Duration::from_millis(300));
        reader.borrow_mut().scroll = 0.0;
        tick_ui(&ui, &reader, 0.016);
        press(150.0, toolbar + 120.0);
        std::thread::sleep(reader_app::LONG_PRESS + std::time::Duration::from_millis(100));
        tick_ui(&ui, &reader, 0.016);
        for k in 0..12 {
            mv(150.0, toolbar + 120.0 + 25.0 * k as f32);
            tick_ui(&ui, &reader, 0.016);
        }
        release(150.0, toolbar + 395.0);
        frame("10-selected-blocks");
        println!(
            "selected {} blocks; copied text starts: {:?}",
            ui.get_selection_count(),
            ui.get_selection_text().chars().take(60).collect::<String>()
        );
        assert!(ui.get_selection_count() >= 3, "long-press drag selects blocks");

        // Their Markdown in the source panel.
        ui.invoke_show_selection_source();
        frame("11-selection-source");

        // The file menu (📂, second toolbar button), in the folder the
        // runner was started from; then into samples/ and open a file.
        ui.invoke_clear_selection();
        ui.set_panel_open(false);
        tap(74.0, 24.0);
        frame("12-file-menu");
        let find = |name: &str| {
            let m = ui.get_files();
            (0..m.row_count()).find(|&i| m.row_data(i).unwrap().name == name)
        };
        if let Some(i) = find("samples") {
            ui.invoke_file_selected(i as i32);
            let j = find("chapter4.md").expect("chapter4.md listed");
            ui.invoke_file_selected(j as i32);
            println!("opened from the menu: {}; menu open: {}", ui.get_doc_title(), ui.get_files_open());
            assert_eq!(ui.get_doc_title(), "chapter4");
            frame("13-opened-from-menu");

            // Its contents: math in headings is typeset like the page.
            tap(26.0, 24.0);
            frame("14-contents-with-math");

            // Tables: the summary table at the end of the chapter, with
            // columns sized to the cells and the long cells wrapped.
            ui.set_toc_open(false);
            {
                let mut r = reader.borrow_mut();
                let d = &r.doc;
                let t = (0..d.blocks.len())
                    .rfind(|&i| d.blocks[i].kind == reader_core::markdown::BlockKind::Table)
                    .expect("a table in chapter 4");
                let to = (r.doc.top_of(t) - 60.0).max(0.0);
                let dy = (to - r.scroll) * r.zoom;
                r.scroll_by(dy);
            }
            for _ in 0..40 {
                std::thread::sleep(std::time::Duration::from_millis(10));
                tick_ui(&ui, &reader, 0.016);
            }
            frame("15-table");

            // Wider than the page: a sideways drag scrolls it.
            {
                let mut r = reader.borrow_mut();
                let d = &r.doc;
                let t = (0..d.blocks.len())
                    .rfind(|&i| d.blocks[i].kind == reader_core::markdown::BlockKind::Table)
                    .unwrap();
                let over = r.doc.display_overflow(t);
                println!("summary table is {over:.0} units wider than the page");
                r.set_pan(t, over);
            }
            frame("16-table-scrolled");
        }
    }

    fn render(window: &MinimalSoftwareWindow) -> tiny_skia::Pixmap {
        let mut buf = vec![PremultipliedRgbaColor::default(); (W * H) as usize];
        slint::platform::update_timers_and_animations();
        window.request_redraw();
        window.draw_if_needed(|r| {
            r.render(&mut buf, W as usize);
        });
        let mut pix = tiny_skia::Pixmap::new(W, H).unwrap();
        for (dst, src) in pix.data_mut().chunks_exact_mut(4).zip(&buf) {
            dst.copy_from_slice(&[src.red, src.green, src.blue, src.alpha]);
        }
        pix
    }
}
