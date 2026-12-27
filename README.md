# TeX Reader

**Live demo: [johnpiwinski.github.io/tex_reader](https://johnpiwinski.github.io/tex_reader/)** (runs in the browser; rebuilt on every push)

A prototype reader for Markdown with LaTeX math, written entirely in Rust, for Android and iOS. Text reflows like a web page. Pinch to zoom makes the text bigger and re-wraps it to the screen, the way Ctrl +/- does on a MathJax page. Tapping a paragraph or an equation shows its source (the paragraph's Markdown, or the equation's LaTeX), and you can select whole blocks and copy their Markdown, for example to paste into an AI chat. A file menu opens Markdown files from the device.

There is no Kotlin, Java, Swift or Objective-C in this repository. The Android entry point is a Rust `android_main` (NativeActivity); on iOS the app is a plain Rust `main` running Slint on UIKit.

| Open at 100% | Pinched to 180% | Tapped an equation | Dark mode |
|---|---|---|---|
| ![](docs/screenshots/1-open-100.png) | ![](docs/screenshots/2-pinched-180.png) | ![](docs/screenshots/4-tapped-equation.png) | ![](docs/screenshots/5-dark.png) |

| Contents sidebar | After tapping "Chapter 4" | Settings | Full-screen contents, dark |
|---|---|---|---|
| ![](docs/screenshots/6-toc-sidebar.png) | ![](docs/screenshots/7-jumped-to-chapter-4.png) | ![](docs/screenshots/8-settings.png) | ![](docs/screenshots/9-toc-fullscreen-dark.png) |

| Selected blocks | Their Markdown | File menu | Contents with math |
|---|---|---|---|
| ![](docs/screenshots/10-selected-blocks.png) | ![](docs/screenshots/11-selection-source.png) | ![](docs/screenshots/12-file-menu.png) | ![](docs/screenshots/14-contents-with-math.png) |

| A wide table | Scrolled sideways |
|---|---|
| ![](docs/screenshots/15-table.png) | ![](docs/screenshots/16-table-scrolled.png) |

**Wide equations.** Display math grows with the zoom exactly like the text. An equation wider than the screen runs past the edge, with a fade on the side that has more, and a sideways drag on it (or a sideways trackpad scroll) moves just that equation.

**Tables.** Pipe tables (GitHub style) are laid out as real tables: columns sized to their contents, the header row bold on a light band, rules above and below the header and between rows, and each column aligned as its delimiter row says (`:--`, `:-:`, `--:`). Cells are typeset like any other text, so math in a cell is real math. When a table is too wide for the screen, its columns share the space and long cells wrap; a column of prose doesn't shrink below about nine words, and if the table still doesn't fit it runs past the edge and scrolls sideways like a wide equation. A tap, long press or copy on a table works on the whole table's Markdown.

**Selecting and copying.** Hold a finger on a block (a paragraph, heading, list item or display equation) for half a second to select it, then drag up or down without lifting to select every block in between; near the top or bottom edge the page scrolls. While anything is selected, a tap adds or removes one block. The bar at the top has **Copy**, which puts the selected blocks' Markdown on the clipboard exactly as it is in the file (neighbouring blocks come out as one stretch of the source, with headings, list markers and `$$` intact), **Source**, which shows that text, and ✕. On the desktop, Ctrl+C copies and Esc clears. A plain tap still shows the source of what you tapped, with a Copy button.

**Opening files.** The 📂 button opens a file menu: folders and Markdown files (`.md`, `.markdown`, `.txt`), plus the bundled sample. Tap a folder to go in, "Up one folder" to go back, a file to open it. The app reopens the last file you opened. On Android it starts in the device's shared storage (what a file manager shows, with Documents and Download). Android 11 and later only let an app read non-media files there with "All files access": the menu has an **Allow access to files** button that opens that switch in Settings for TeX Reader, and the list appears once you turn it on and come back. On iOS the menu shows the app's own Documents folder, which the Files app lists under "On My iPhone" or "On My iPad" > TeX Reader, so you can copy files there. On the desktop it starts in the current folder.

**Table of contents.** The ☰ button slides out a sidebar from the left listing every heading in the file: chapters, sections, subsections and subsubsections (and deeper), indented by level with a guide line per level. The section you're reading is highlighted. Tapping an entry jumps there and closes the list. The ⚙ settings menu has a switch to show the contents full screen instead of as a sidebar, and the dark mode switch. Each entry is typeset by the same engine as the page, so math in a heading is real math in the list (fractions, $\mathbb{RP}^n$, cup products), and long titles wrap instead of being cut off. The list's pictures are made once per document, theme and list width: all titles of one heading level go into one small document, so their equations cost one Typst compile per level.

These are screenshots of the real Slint UI at phone size (412 × 892 logical px at 2.625×), produced by `tex-reader --headless`. The pinch was fed through the app's gesture callbacks; the drag, the long-press selection and the taps (on an equation, on ☰, on a contents entry, on ⚙, on 📂) went through Slint's own pointer events. The bundled sample is two chapters of algebraic topology.

## Try it in a browser

The [live demo](https://johnpiwinski.github.io/tex_reader/) is rebuilt from `main` on every push by [`.github/workflows/pages.yml`](.github/workflows/pages.yml).

It's the same Rust as the phone app, compiled to WebAssembly, with Slint drawing into a `<canvas>` with its software renderer. Pinch works on a touch screen; with a mouse, drag to scroll and Ctrl+wheel (or the + and − buttons) to zoom. The file menu opens a Markdown file from your computer or tablet through the browser's file picker, and dropping a file on the page opens it too; the file stays in the browser. Copy writes to the clipboard. The first visit downloads about 20 MB (most of it the math fonts and Typst); the browser keeps it after that.

Before publishing, the workflow opens the built page in headless Chrome and checks that the reader draws a page of text and that the contents and file-menu buttons change the screen (`web/smoke.mjs`). To build it yourself:

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.131   # the version in Cargo.lock
cargo build --release --target wasm32-unknown-unknown --lib -p reader-app
wasm-bindgen --target web --no-typescript --out-dir site/pkg target/wasm32-unknown-unknown/release/reader_app.wasm
cp web/index.html site/ && python3 -m http.server --directory site
```

## Status

- **Works on desktop** (Linux tested), headless and windowed, and in the browser (see above).
- **iOS: builds and starts in the simulator**, on GitHub's macOS machines (see [iOS](#ios)). On the latest run it was still running in an iPhone 17 simulator (iOS 26.2) after 20 seconds, and its screenshot was 92% light page and 6% dark text, as a page of text should be. A real iPhone needs the app signed first.
- **Android: builds and runs in the emulator**, on GitHub's Linux machines (see [Building for Android](#building-for-android)). The signed APK is about 56 MB (arm64 and x86_64 in one file). On the latest run it installed on an Android 14 emulator, took the window focus, was still running after 15 seconds, and its screenshot was 93% light page and 4% dark text. It hasn't been tried on a real phone yet.
- There's no AI in the app: selecting and copying is how text gets out.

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
  src/theme.rs       light and dark colours
  src/plain.rs       LaTeX as plain Unicode text (contents fallback)
  examples/bench.rs  the timings above
  examples/mitex_aliases.rs   finds LaTeX commands the prelude doesn't define
  examples/eqsheet.rs         renders a list of equations to one PNG
crates/reader-app    the Slint app (Android, iOS and desktop)
  ui/app.slint       toolbar, page area, selection bar, source panel, file menu
  src/lib.rs         gestures, selection, zoom anchoring, android_main
  src/files.rs       folder listing, last-file memory
  src/platform.rs    Android file-access permission through JNI
  src/web.rs         browser start-up, file picker, clipboard
  src/main.rs        desktop and iOS entry point, --headless screenshot mode
ios/                 .app bundling, simulator smoke test (used by the workflow)
.github/workflows/ios.yml   iOS build on GitHub's macOS machines
.github/workflows/android.yml   APK build and emulator test on GitHub's Linux machines
.github/workflows/pages.yml     web build, headless-Chrome check, GitHub Pages
web/                 the demo page and its browser check
android/             emulator smoke test (used by the workflow)
samples/chapter.md   a homology chapter with ~120 equations
samples/chapter4.md  a short cohomology chapter (the app bundles both)
```

## Running on the desktop

```sh
cargo run --release -p reader-app -- samples/chapter.md
```

Drag or use the wheel to scroll. Ctrl+wheel, the + and − buttons, or the `+`, `-` and `0` keys zoom. The `d` key or the switch in ⚙ settings toggles dark mode, which starts from the system setting. ☰ or the `t` key opens the table of contents. Click a word or an equation to open the panel with its source. Trackpad pinch works where winit reports it.

Without a display:

```sh
cargo run --release -p reader-app -- --headless out_dir [file.md]
```

Tests: `cargo test --release --workspace` (21 tests: display math scaling with the text, also after starting in a window with no size yet (as in the browser), wide equations scrolling sideways, contents entries typeset with their math and wrapped, long-press selection and the Markdown it copies, the file menu's listing, the table of contents listing every heading level and jumping exactly even right after a zoom, dark-mode equation recolouring, Markdown splitting, symbol renames, equation baselines, lazy zoom matching a full relayout, height estimates staying sane through a long pinch, hit testing for words and inline/display equations, pinch anchoring, drag vs tap).

## Building for Android

Every push runs [`.github/workflows/android.yml`](.github/workflows/android.yml) on a GitHub-hosted Ubuntu machine (free for public repositories), which already has the Android SDK and NDK. It:

1. installs JDK 17, the two Rust Android targets and `cargo-apk` 0.10,
2. signs with the repository's stored key if there is one, otherwise a throwaway key made with `keytool` (no keys are stored in the repository), and runs `cargo apk build --release --lib` in `crates/reader-app`,
3. checks the APK's package name with `aapt2` and its signature with `apksigner`,
4. starts an Android 14 emulator (x86_64, software GPU), installs the APK, launches it, and checks that it holds the window focus, is still running after 15 seconds, and that its screenshot looks like a page of text (`android/emulator-smoke.sh`, which also prints a rough text picture of the screen into the log),
5. uploads the APK, the emulator screenshot and the log as the run's `tex-reader-android` artifact,
6. on a `v*` tag, or when run by hand with a release tag, publishes a GitHub release with the APK attached.

**To get the APK**, open the [Releases page](https://github.com/JohnPiwinski/tex_reader/releases) and download the `.apk` from the newest release on your phone. To make a new release, open Actions → Android → Run workflow, type a tag such as `v0.2.0` and press Run workflow (this works from the GitHub app or a phone browser). Pushing a version tag (`git tag v0.2.0 && git push origin v0.2.0`) does the same. The workflow builds the APK, tests it in the emulator and publishes the release only if that passes. Every push also leaves the APK as the run's `tex-reader-android` artifact under the Actions tab.

**Signing.** Android only installs an update over an existing app if both are signed with the same key. Without a stored key the workflow makes a throwaway one each run, so a newer APK won't install over an older one: uninstall first (this deletes the app's data, which for now is nothing). To fix that, make one keystore and store it as two repository secrets, `ANDROID_KEYSTORE_BASE64` (the file, base64-encoded) and `ANDROID_KEYSTORE_PASSWORD`, under Settings → Secrets and variables → Actions. The workflow then signs every build with it. The keystore itself never goes in the repository; keep a copy, since losing it means users have to uninstall once more.

To build it yourself:

1. Install the Android SDK with platform 34 or newer and build-tools 35 or newer, the NDK (r26 or newer), and JDK 17. Set `ANDROID_HOME` and `ANDROID_NDK_ROOT`.
2. `rustup target add aarch64-linux-android x86_64-linux-android`
3. `cargo install cargo-apk`
4. `cd crates/reader-app && cargo apk build --release --lib`, then `cargo apk run --release --lib` with a phone connected. Without a release key configured, set `CARGO_APK_RELEASE_KEYSTORE` and `CARGO_APK_RELEASE_KEYSTORE_PASSWORD` to a debug keystore, as the workflow does.

The app opens the bundled sample chapters until you open a file with 📂. The emulator test in the workflow also puts a Markdown file in Documents, turns on file access, and opens it through the file menu with taps on the screen (the last run did: folder button, Documents, the file).

## iOS

Every push runs [`.github/workflows/ios.yml`](.github/workflows/ios.yml) on a GitHub-hosted Mac (free for public repositories). It:

1. runs the tests on macOS,
2. builds `tex-reader` for the Apple-silicon simulator and wraps it in `TeXReader.app` (`ios/build.sh sim`),
3. starts it in a fresh iPhone simulator, checks it's still running after 20 seconds, and checks the screenshot looks like a page of text (`ios/simulator-smoke.sh`),
4. builds an unsigned device app and `TeXReader-unsigned.ipa` (`ios/build.sh device`),
5. uploads the simulator app, the .ipa and the screenshot as the run's `tex-reader-ios` artifact.

On iOS, Slint's winit backend draws with Skia on Metal; nothing iOS-specific is in our code. No Xcode project is needed: `ios/build.sh` puts the binary and an `Info.plist` into an `.app` folder.

**Putting it on a real iPhone** needs Apple's signing, which can't happen in CI without your Apple account:

- With a Mac: `ios/build.sh device`, then sign the app with your Apple ID's development certificate and a provisioning profile that includes your phone (Xcode creates both when you sign in under Settings → Accounts), and install it with Xcode's Devices window. Set `BUNDLE_ID` to an identifier of your own first.
- Without a Mac: tools such as AltStore or Sideloadly re-sign an `.ipa` with a free Apple ID from a Windows PC and install it over USB. With a free Apple ID the app stops opening after 7 days and has to be re-signed. A paid developer account ($99 a year) gives one-year signatures and TestFlight.
- With the Apple ID's certificate stored as GitHub secrets, the workflow could sign the device build too. That isn't set up, so the repository holds no Apple credentials.

## Notes on Rust for Android, from building this

- **The build itself was uneventful.** On a machine with the SDK and NDK, `cargo apk build` produced a working APK on the first try once the tools were in place; every problem along the way was in the CI scripts around the emulator, not in Rust. Building Typst, Parley, Skia and Slint for two Android targets took about 13 minutes on GitHub's machines (7 minutes for arm64, 6 for x86_64).
- **`cargo apk` needs a little help.** `cargo-apk` 0.10 is run with `--lib` here, because the crate also has a desktop binary, and a `--release` build won't sign without a keystore, so CI makes a throwaway one. `cargo-apk` is in maintenance mode; `xbuild` and `cargo-ndk` plus Gradle are the alternatives.
- **The APK is big.** About 56 MB for two architectures after stripping, mostly Typst (with its fonts) and Skia. One architecture per APK, or an Android App Bundle, would roughly halve what a phone downloads.
- **Mind the status bar.** Slint draws the Android window edge to edge, so a toolbar at y = 0 sits under the status bar, which takes the taps. Slint's `Window.safe-area-insets` gives the size of the system bars; the layout here pads by it. Only tapping the toolbar in the emulator showed this.
- **Slint's Android backend still compiles Java.** Our code has none, but Slint's build script compiles a small Java helper (`SlintAndroidJavaHelper.java`) with `javac` and `d8`. So you still need a JDK and the SDK build tools. It also needs a recent `android.jar`: against API 23 (all that Ubuntu packages) it fails, because the helper uses `android.window`, which is API 33+. Slint's own build script warns that JDK 21 plus older build tools breaks the dex step.
- **On Android, Slint always draws with Skia.** The Android backend depends on the Skia renderer (C++ through `skia-safe`), which downloads prebuilt Skia binaries or builds Skia from source. The pure Rust renderers (software, FemtoVG) that the desktop build uses aren't selectable there in 1.19.1.
- **Even "pure Rust" crates need the NDK's C compiler.** Typst depends on `stacker`, which builds a small assembly file through `psm`. `cargo check --target aarch64-linux-android` stops without `aarch64-linux-android-clang`. A one-line wrapper around the system clang (`clang --target=aarch64-linux-android26`) was enough to type-check `reader-core` for Android. Linking needs the NDK's sysroot.
- **No path around Google's downloads.** The SDK, NDK and emulator all come from `dl.google.com`. Debian/Ubuntu package an old SDK (API 23, build-tools 29) and no NDK.
- **Gestures are in good shape.** Slint turns two-finger touch into its `ScaleRotateGestureHandler` in the core, so pinch needs no platform code. I couldn't test it on a device.
- **Files without Java, mostly.** Android's own file picker (the Storage Access Framework) can't be used from a NativeActivity: it hands its answer back through `onActivityResult`, which a NativeActivity never passes on to native code, so using it needs a small Java subclass. The file menu here instead reads shared storage with plain `std::fs`, which on Android 11+ needs "All files access". Checking that permission and opening its Settings page are a few JNI calls from Rust (the `jni` crate), and the clipboard goes through Slint, so there's still no Java of our own. The catch: "All files access" is a broad permission that Google Play only allows for some kinds of app, which is fine for an APK you install yourself. Opening a file from another app ("Open with") would also need the activity's intents, which NativeActivity only reports at start.
- **GPU drawing looks feasible.** Slint 1.19.1 has `unstable-wgpu-30`, and Vello 0.12.1 uses wgpu 30, so the versions line up for drawing the page with Vello into a texture that Slint shows (Slint's `wgpu_texture` example). On Android that feature goes through the Skia renderer's wgpu support. I didn't try it, since there's no GPU here to test on.

## LaTeX coverage

MiTeX converts LaTeX to Typst source that calls helper functions (`mitexsqrt`, `aligned`, `pmatrix`, ...). MiTeX ships those in a Typst package; this repository defines them itself in `src/prelude.typ`, covering every command in MiTeX's default command table (checked by `examples/mitex_aliases.rs`). A few symbol names MiTeX emits were renamed in newer Typst, so `math.rs` swaps them for the Unicode characters. `\varprojlim` and a few others are rewritten into commands MiTeX knows. MiTeX takes a custom command table, but its converter ignores it and only its parser reads it, so rewriting the input is the reliable way.

An equation that fails, in MiTeX or in Typst, is shown as red LaTeX source in place, and the rest of the document still typesets.

Known gaps: `\(...\)` and `\[...\]` delimiters aren't recognised yet (only `$` and `$$`). `\tag` and numbering are ignored. A display equation wider than the screen is shrunk to fit rather than scrolled sideways.

## Notes on Rust for iOS

- It took no platform code. Slint's winit backend already handles UIKit, the on-screen keyboard and scene lifecycle on iOS, and `skia-bindings` downloads a prebuilt Skia for the iOS targets.
- There's no `cargo` command for the `.app` bundle or signing, so `ios/build.sh` does the bundling by hand. Signing stays with Apple's tools.
- `reader-core` also type-checks for `aarch64-apple-ios` and `aarch64-apple-ios-sim` on Linux, with a clang wrapper for `psm` and an empty `SDKROOT`. Linking needs Apple's SDK, which only ships with Xcode on macOS.

## Not done yet

- Selecting part of a paragraph or part of an equation (selection works on whole blocks).
- GPU drawing.
- Android's own file picker and "Open with" from other apps (see the notes above).
- Testing on a real phone (iOS has only run in the simulator, Android only in the emulator).

## Licences of the parts

This code doesn't have a licence yet. Slint is available under GPLv3, its royalty-free licence (free for desktop and mobile apps, with attribution required), or a paid licence. Typst, MiTeX, Parley, pulldown-cmark and tiny-skia are MIT and/or Apache-2.0 (tiny-skia is BSD-3-Clause). The embedded fonts come from the `typst-assets` crate: New Computer Modern is under the GUST Font License, and DejaVu Sans Mono under the DejaVu fonts licence (Bitstream Vera terms).
