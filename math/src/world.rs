//! The world an equation is set in: Typst's standard library, our math
//! fonts, the packages we bundle, and nothing else. No files are read and
//! nothing is downloaded; an import of anything we don't bundle fails.

use std::collections::HashMap;
use std::sync::LazyLock;

use typst::diag::{FileError, FileResult};
use typst::foundations::{Bytes, Datetime, Duration};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};

use crate::packages;

/// A math font we bundle. Each brings its own Latin letters and digits,
/// which set the words and numbers inside an equation, so an equation is
/// all in one face.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MathFont {
    /// New Computer Modern Math: Knuth's Computer Modern, as TeX sets it.
    /// GUST Font License (LPPL 1.3c).
    #[default]
    NewComputerModern,
    /// STIX Two Math: a Times-like face, as scientific publishers set it.
    /// SIL Open Font License 1.1.
    StixTwo,
}

impl MathFont {
    /// Its family name, as Typst's `text(font: ..)` takes it.
    pub fn family(self) -> &'static str {
        match self {
            MathFont::NewComputerModern => "New Computer Modern Math",
            MathFont::StixTwo => "STIX Two Math",
        }
    }

    fn bytes(self) -> &'static [u8] {
        match self {
            MathFont::NewComputerModern => include_bytes!("../fonts/NewCMMath-Regular.otf"),
            MathFont::StixTwo => include_bytes!("../fonts/STIXTwoMath-Regular.otf"),
        }
    }
}

/// What every equation shares: the library, the fonts, and the book that
/// lists them. Built once.
struct Shared {
    library: LazyHash<Library>,
    book: LazyHash<FontBook>,
    fonts: Vec<Font>,
}

static SHARED: LazyLock<Shared> = LazyLock::new(|| {
    let fonts: Vec<Font> = [MathFont::NewComputerModern, MathFont::StixTwo]
        .into_iter()
        .flat_map(|f| Font::iter(Bytes::new(f.bytes())))
        .collect();
    Shared {
        library: LazyHash::new(Library::default()),
        book: LazyHash::new(FontBook::from_fonts(&fonts)),
        fonts,
    }
});

/// The one source an equation is: `/main.typ`, its text replaced each time.
static MAIN: LazyLock<FileId> =
    LazyLock::new(|| RootedPath::new(VirtualRoot::Project, VirtualPath::new("/main.typ").unwrap()).intern());

/// One equation's world: its source, over what every equation shares.
pub(crate) struct MathWorld {
    main: Source,
}

impl MathWorld {
    pub(crate) fn new(text: String) -> Self {
        MathWorld { main: Source::new(*MAIN, text) }
    }
}

impl World for MathWorld {
    fn library(&self) -> &LazyHash<Library> {
        &SHARED.library
    }

    fn book(&self) -> &LazyHash<FontBook> {
        &SHARED.book
    }

    fn main(&self) -> FileId {
        *MAIN
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == *MAIN {
            return Ok(self.main.clone());
        }
        let bytes = self.file(id)?;
        let text = std::str::from_utf8(bytes.as_slice()).map_err(|_| FileError::InvalidUtf8)?;
        Ok(cached_source(id, text))
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        let path = id.vpath().get_without_slash().to_string();
        match id.root() {
            VirtualRoot::Package(spec) => packages::file(spec, &path)
                .ok_or_else(|| FileError::NotFound(path.into())),
            VirtualRoot::Project => Err(FileError::NotFound(path.into())),
        }
    }

    fn font(&self, index: usize) -> Option<Font> {
        SHARED.fonts.get(index).cloned()
    }

    fn today(&self, _offset: Option<Duration>) -> Option<Datetime> {
        None
    }
}

static SOURCES: LazyLock<std::sync::Mutex<HashMap<FileId, Source>>> = LazyLock::new(Default::default);

/// A package's source, parsed once (until a package is swapped).
fn cached_source(id: FileId, text: &str) -> Source {
    SOURCES.lock().unwrap().entry(id).or_insert_with(|| Source::new(id, text.to_string())).clone()
}

/// Forgets the packages' parsed sources, when one is swapped.
pub(crate) fn forget_sources() {
    SOURCES.lock().unwrap().clear();
}
