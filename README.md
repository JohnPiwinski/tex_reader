# TeX Reader

A prototype reader for Markdown with LaTeX math, written entirely in Rust, aimed at Android. Text reflows like a web page. Pinch to zoom makes the text bigger and re-wraps it to the screen, the way Ctrl +/- does on a MathJax page. Tapping a paragraph or an equation gives you its source (the paragraph's Markdown, or the equation's LaTeX) as text, ready to hand to an AI.

There is no Kotlin or Java in this repository. The Android entry point is a Rust `android_main` (NativeActivity).

| Open at 100% | Pinched to 180% | Tapped an equation |
|---|---|---|
| ![](docs/screenshots/1-open-100.png) | ![](docs/screenshots/2-pinched-180.png) | ![](docs/screenshots/4-tapped-equation.png) |

These are screenshots of the real Slint UI at phone size (412 × 892 logical px at 2.625×), produced by `tex-reader --headless`. The pinch was fed through the app's gesture callbacks; the drag and the tap went through Slint's own pointer events.

## Status

- **Works on desktop** (Linux tested), headless and windowed.
- **Android: not built yet.** The code has an Android entry point and `cargo apk` metadata, and the layout core type-checks for `aarch64-linux-android`. But no APK was built, because the machine this was written on can't reach Google's download server for the Android SDK and NDK. See [Building for Android](#building-for-android).
- The AI hand-off is a stub. The panel shows the exact text that would be sent, with Copy and Send buttons. Send doesn't call anything.

## How zoom stays fast

Recompiling a chapter on every zoom step would lag, so nothing is recompiled. The work splits like this:

**Done once, when a file opens**

1. Markdown is parsed (pulldown-cmark, with `$...$` and `$$...$$` math).
2. Every equation is converted from LaTeX to Typst math by MiTeX and typeset by Typst, all in one Typst compile, one equation per page. Each result is kept as a vector frame, plus its width, height and baseline.
3. Every paragraph is shaped by Parley. Inline equations are boxes of fixed size inside the text, sitting on the text baseline.

**Done on a zoom step**

Everything is measured in one unit: a Typst point at the reference font size (16), which is also a Parley pixel at that size. Zooming never changes a font size. It changes two numbers: the scale the page is drawn at, and the column width in those units (screen width ÷ zoom). Since unhinted glyphs scale exactly, "16 px text in a 412 px column at 180%" is the same layout as "16 px text in a 229 px column, drawn 1.8× bigger".

So a zoom step only re-runs Parley's line breaker, which reuses the shaped glyphs and just walks their advances. Equations aren't touched at all; they are fixed-size boxes that get drawn bigger. It re-breaks the paragraphs on screen first and gives the rest of the document a height estimate. The rest is re-broken a few blocks per frame after your fingers lift, and the scroll position is anchored to the paragraph under the pinch so the estimates never make the page jump.

### Timings

From `cargo run --release -p reader-core --example bench`: the sample chapter repeated 6 times (38 KB of Markdown, 366 blocks, 744 equations), a simulated 1080 × 2400 screen at 2.75×, and a pinch from 100% to 200% in 30 steps. These were measured on one core of a 2.1 GHz Xeon cloud machine, not a phone, so expect a phone to be slower by some factor I haven't measured.

| Step | Time |
|---|---|
| Open the file: parse, typeset all 744 equations, shape | 58–80 ms (Typst is ~85% of it) |
| Re-break the **whole** document at a new width | 0.4–0.7 ms |
| One pinch step (re-break visible paragraphs, re-anchor) | 0.05–0.1 ms |
| Re-break the rest after the pinch (279 blocks, 14 frames) | 0.7–1.1 ms in total |
| Draw one frame during the pinch (CPU) | 14–18 ms |
| Draw one frame while scrolling at a fixed zoom (CPU) | ~7 ms |

The layout side turned out to be cheap enough that even re-breaking the whole chapter every frame would fit easily. The lazy scheme is still there, since a longer book or a slower phone could need it.

Drawing is the expensive part, which is the opposite of the original worry. It's done on the CPU with tiny-skia. During a pinch every glyph is filled from its outline at the new size, and equations already drawn are stretched from their last bitmap, then redrawn sharp when the fingers lift. At rest, glyph bitmaps are cached by size. Moving drawing to the GPU is the obvious next step (see below).

## Layout of the repository

```
crates/reader-core   the reading view: no UI toolkit, no platform code
  src/markdown.rs    Markdown -> blocks, each with its source byte range
  src/math.rs        LaTeX -> Typst (MiTeX) -> one frame per equation
  src/prelude.typ    Typst definitions for the helpers MiTeX's output calls
  src/layout.rs      Parley paragraphs, zoom/re-break, hit testing
  src/render.rs      tiny-skia drawing of the visible part
  examples/bench.rs  the timings above
  examples/mitex_aliases.rs   finds LaTeX commands the prelude doesn't define
  examples/eqsheet.rs         renders a list of equations to one PNG
crates/reader-app    the Slint app (Android + desktop)
  ui/app.slint       toolbar, page area, AI context panel
  src/lib.rs         gestures, zoom anchoring, android_main
  src/main.rs        desktop runner and --headless screenshot mode
samples/chapter.md   a homology chapter with ~120 equations
```

## Running on the desktop

```sh
cargo run --release -p reader-app -- samples/chapter.md
```

Drag or use the wheel to scroll. Ctrl+wheel, the + and − buttons, or the `+`, `-` and `0` keys zoom. Click a word or an equation to open the panel with its source. Trackpad pinch works where winit reports it.

Without a display:

```sh
cargo run --release -p reader-app -- --headless out_dir [file.md]
```

Tests: `cargo test --release --workspace` (12 tests: Markdown splitting, symbol renames, equation baselines, lazy zoom matching a full relayout, height estimates staying sane through a long pinch, hit testing for words and inline/display equations, pinch anchoring, drag vs tap).

## Building for Android

This is the intended route. It is **untested**, because the toolchain couldn't be downloaded where this was written.

1. Install the Android SDK with platform 34 or newer and build-tools 35 or newer, the NDK (r26 or newer), and JDK 17. Set `ANDROID_HOME` and `ANDROID_NDK_ROOT`.
2. `rustup target add aarch64-linux-android`
3. `cargo install cargo-apk`
4. `cd crates/reader-app && cargo apk build --release`, then `cargo apk run --release` with a phone connected.

The app opens the bundled sample chapter, since there's no file picker yet.

## Notes on Rust for Android, from building this

- **Slint's Android backend still compiles Java.** Our code has none, but Slint's build script compiles a small Java helper (`SlintAndroidJavaHelper.java`) with `javac` and `d8`. So you still need a JDK and the SDK build tools. It also needs a recent `android.jar`: against API 23 (all that Ubuntu packages) it fails, because the helper uses `android.window`, which is API 33+. Slint's own build script warns that JDK 21 plus older build tools breaks the dex step.
- **On Android, Slint always draws with Skia.** The Android backend depends on the Skia renderer (C++ through `skia-safe`), which downloads prebuilt Skia binaries or builds Skia from source. The pure Rust renderers (software, FemtoVG) that the desktop build uses aren't selectable there in 1.19.1.
- **Even "pure Rust" crates need the NDK's C compiler.** Typst depends on `stacker`, which builds a small assembly file through `psm`. `cargo check --target aarch64-linux-android` stops without `aarch64-linux-android-clang`. A one-line wrapper around the system clang (`clang --target=aarch64-linux-android26`) was enough to type-check `reader-core` for Android. Linking needs the NDK's sysroot.
- **No path around Google's downloads.** The SDK, NDK and emulator all come from `dl.google.com`. Debian/Ubuntu package an old SDK (API 23, build-tools 29) and no NDK.
- **Gestures are in good shape.** Slint turns two-finger touch into its `ScaleRotateGestureHandler` in the core, so pinch needs no platform code. I couldn't test it on a device.
- **Things that still need Java/JNI:** opening files (Android's file picker is an Intent), sharing text to another app, and calling an AI service with the platform's network stack (a Rust HTTP client would work instead). This prototype bundles one sample file for that reason.
- **GPU drawing looks feasible.** Slint 1.19.1 has `unstable-wgpu-30`, and Vello 0.12.1 uses wgpu 30, so the versions line up for drawing the page with Vello into a texture that Slint shows (Slint's `wgpu_texture` example). On Android that feature goes through the Skia renderer's wgpu support. I didn't try it, since there's no GPU here to test on.

## LaTeX coverage

MiTeX converts LaTeX to Typst source that calls helper functions (`mitexsqrt`, `aligned`, `pmatrix`, ...). MiTeX ships those in a Typst package; this repository defines them itself in `src/prelude.typ`, covering every command in MiTeX's default command table (checked by `examples/mitex_aliases.rs`). A few symbol names MiTeX emits were renamed in newer Typst, so `math.rs` swaps them for the Unicode characters. `\varprojlim` and a few others are rewritten into commands MiTeX knows. MiTeX takes a custom command table, but its converter ignores it and only its parser reads it, so rewriting the input is the reliable way.

An equation that fails, in MiTeX or in Typst, is shown as red LaTeX source in place, and the rest of the document still typesets.

Known gaps: `\(...\)` and `\[...\]` delimiters aren't recognised yet (only `$` and `$$`). `\tag` and numbering are ignored. A display equation wider than the screen is shrunk to fit rather than scrolled sideways.

## Not done yet

- Text selection (a tap gives a word and its paragraph, not a range).
- GPU drawing.
- A file picker and a real AI call.
- Dark mode.
- Testing on a phone.

## Licences of the parts

This code doesn't have a licence yet. Slint is available under GPLv3, its royalty-free licence (free for desktop and mobile apps, with attribution required), or a paid licence. Typst, MiTeX, Parley, pulldown-cmark and tiny-skia are MIT and/or Apache-2.0 (tiny-skia is BSD-3-Clause). The embedded fonts come from the `typst-assets` crate: New Computer Modern is under the GUST Font License, and DejaVu Sans Mono under the DejaVu fonts licence (Bitstream Vera terms).
