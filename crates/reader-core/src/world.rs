//! A minimal in-memory Typst `World`: one main source, embedded fonts, no
//! files, no packages, no clock. It is all the equation typesetter needs.

use std::sync::{Arc, OnceLock};

use typst::diag::{FileError, FileResult};
use typst::foundations::{Bytes, Datetime, Duration};
use typst::syntax::{FileId, Source};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};

/// Fonts and the standard library, shared by every compile. Building them
/// parses the embedded font files once.
pub struct Assets {
    pub library: LazyHash<Library>,
    pub book: LazyHash<FontBook>,
    pub fonts: Vec<Font>,
}

impl Assets {
    pub fn get() -> &'static Arc<Assets> {
        static ASSETS: OnceLock<Arc<Assets>> = OnceLock::new();
        ASSETS.get_or_init(|| {
            let fonts: Vec<Font> = crate::fonts::all()
                .iter()
                .flat_map(|data| Font::iter(Bytes::new(*data)))
                .collect();
            let book = FontBook::from_fonts(&fonts);
            Arc::new(Assets {
                library: LazyHash::new(Library::default()),
                book: LazyHash::new(book),
                fonts,
            })
        })
    }
}

/// A world with exactly one source file.
pub struct MathWorld {
    assets: Arc<Assets>,
    main: Source,
}

impl MathWorld {
    pub fn new(text: String) -> Self {
        Self {
            assets: Assets::get().clone(),
            main: Source::detached(text),
        }
    }

    pub fn source_text(&self) -> &str {
        self.main.text()
    }

    pub fn main_source(&self) -> &Source {
        &self.main
    }
}

impl World for MathWorld {
    fn library(&self) -> &LazyHash<Library> {
        &self.assets.library
    }

    fn book(&self) -> &LazyHash<FontBook> {
        &self.assets.book
    }

    fn main(&self) -> FileId {
        self.main.id()
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main.id() {
            Ok(self.main.clone())
        } else {
            Err(FileError::AccessDenied)
        }
    }

    fn file(&self, _id: FileId) -> FileResult<Bytes> {
        Err(FileError::AccessDenied)
    }

    fn font(&self, index: usize) -> Option<Font> {
        self.assets.fonts.get(index).cloned()
    }

    fn today(&self, _offset: Option<Duration>) -> Option<Datetime> {
        None
    }
}
