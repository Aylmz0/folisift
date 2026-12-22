use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use typst::LibraryExt;
use typst::diag::{FileError, FileResult};
use typst::foundations::{Bytes, Datetime};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, World};

static FONT_DATA: [&[u8]; 11] = [
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../templates/fonts/NotoSerif-Regular.ttf"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../templates/fonts/NotoSerif-Bold.ttf"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../templates/fonts/NotoSerif-Italic.ttf"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../templates/fonts/NotoSerif-BoldItalic.ttf"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../templates/fonts/Inter-Regular.ttf"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../templates/fonts/Inter-Medium.ttf"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../templates/fonts/Inter-SemiBold.ttf"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../templates/fonts/Inter-Bold.ttf"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../templates/fonts/Inter-Italic.ttf"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../templates/fonts/Inter-BoldItalic.ttf"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../templates/fonts/NotoSansMono-Regular.ttf"
    )),
];

static EMBEDDED_FONTS: LazyLock<Vec<Font>> = LazyLock::new(|| {
    let mut fonts = Vec::new();
    for data in FONT_DATA {
        fonts.extend(Font::iter(Bytes::new(data)));
    }
    fonts
});

/// Number of font faces embedded in the binary.
pub fn font_count() -> usize {
    EMBEDDED_FONTS.len()
}

static LIBRARY: LazyLock<LazyHash<Library>> =
    LazyLock::new(|| LazyHash::new(Library::builder().build()));

/// Font file extensions Typst can load.
const FONT_EXTENSIONS: [&str; 3] = ["ttf", "otf", "ttc"];
/// Guard against a config pointing at a whole home directory.
const MAX_LOCAL_FONT_FILES: usize = 256;
const MAX_FONT_DIR_DEPTH: usize = 8;

pub struct TypstWorld {
    root: PathBuf,
    main: FileId,
    source: Source,
    book: LazyHash<FontBook>,
    fonts: Vec<Font>,
    today: Datetime,
}

impl TypstWorld {
    /// Build a world from guide content.
    ///
    /// `font_dirs` must already have been resolved by the workspace sandbox;
    /// every font file is still canonicalized against its directory here so a
    /// symlink cannot smuggle in a file from outside it. `date` is a strict
    /// `YYYY-MM-DD` string; `None` uses [`folisift_core::date::DEFAULT_DATE`].
    pub fn new(
        root: &Path,
        source_text: String,
        font_dirs: &[PathBuf],
        date: Option<&str>,
    ) -> Result<Self, String> {
        let root = root
            .canonicalize()
            .map_err(|error| format!("invalid guide root {}: {error}", root.display()))?;
        let path = VirtualPath::new("main.typ")
            .map_err(|error| format!("invalid Typst main path: {error}"))?;
        let main = FileId::new(RootedPath::new(VirtualRoot::Project, path));
        let (fonts, book) = load_fonts(font_dirs)?;
        let value = date.unwrap_or(folisift_core::date::DEFAULT_DATE);
        let (year, month, day) = folisift_core::date::parse(value)?;
        let today = Datetime::from_ymd(year, month, day)
            .ok_or_else(|| format!("date {value:?} is not a valid Typst datetime"))?;
        Ok(Self {
            root,
            main,
            source: Source::new(main, source_text),
            book,
            fonts,
            today,
        })
    }

    /// Families available to this world: the 11 embedded faces plus any
    /// allow-listed local fonts.
    pub fn families(&self) -> BTreeSet<&str> {
        self.fonts
            .iter()
            .map(|font| font.info().family.as_str())
            .collect()
    }

    /// Total faces available to this world.
    pub fn face_count(&self) -> usize {
        self.fonts.len()
    }
}

impl World for TypstWorld {
    fn library(&self) -> &LazyHash<Library> {
        &LIBRARY
    }

    fn book(&self) -> &LazyHash<FontBook> {
        &self.book
    }

    fn main(&self) -> FileId {
        self.main
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main {
            return Ok(self.source.clone());
        }
        let bytes = self.file(id)?;
        let text = std::str::from_utf8(bytes.as_slice())
            .map_err(|_| FileError::InvalidUtf8)?
            .to_string();
        Ok(Source::new(id, text))
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        let path = id.vpath().realize(&self.root).map_err(FileError::Realize)?;
        if !path.starts_with(&self.root) {
            return Err(FileError::AccessDenied);
        }
        let bytes = std::fs::read(&path).map_err(|error| FileError::from_io(error, &path))?;
        Ok(Bytes::new(bytes))
    }

    fn font(&self, index: usize) -> Option<Font> {
        self.fonts.get(index).cloned()
    }

    fn today(&self, _offset: Option<typst::foundations::Duration>) -> Option<Datetime> {
        Some(self.today)
    }
}

/// Digest of every local font file that would be loaded from `font_dirs`.
///
/// Used by the build cache so a font swap cannot return an old PDF.
pub fn font_dir_digest(font_dirs: &[PathBuf]) -> Result<String, String> {
    let mut files = Vec::new();
    for dir in font_dirs {
        collect_font_files(dir, 0, &mut files)?;
    }
    files.sort();
    files.dedup();
    let mut hasher = blake3::Hasher::new();
    for path in files {
        hasher.update(path.to_string_lossy().as_bytes());
        let bytes = std::fs::read(&path)
            .map_err(|error| format!("cannot read font {}: {error}", path.display()))?;
        hasher.update(&bytes);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

fn load_fonts(font_dirs: &[PathBuf]) -> Result<(Vec<Font>, LazyHash<FontBook>), String> {
    let mut files = Vec::new();
    for dir in font_dirs {
        collect_font_files(dir, 0, &mut files)?;
    }
    files.sort();
    files.dedup();
    if files.len() > MAX_LOCAL_FONT_FILES {
        return Err(format!(
            "font directories contain {} files; the limit is {MAX_LOCAL_FONT_FILES}",
            files.len()
        ));
    }
    let mut fonts = EMBEDDED_FONTS.clone();
    for path in files {
        let bytes = std::fs::read(&path)
            .map_err(|error| format!("cannot read font {}: {error}", path.display()))?;
        let loaded = Font::iter(Bytes::new(bytes)).collect::<Vec<_>>();
        if loaded.is_empty() {
            return Err(format!(
                "{} is not a usable TrueType/OpenType font",
                path.display()
            ));
        }
        fonts.extend(loaded);
    }
    let book = LazyHash::new(FontBook::from_fonts(fonts.iter()));
    Ok((fonts, book))
}

fn collect_font_files(dir: &Path, depth: usize, files: &mut Vec<PathBuf>) -> Result<(), String> {
    if depth > MAX_FONT_DIR_DEPTH {
        return Err(format!(
            "font directory {} is nested deeper than {MAX_FONT_DIR_DEPTH} levels",
            dir.display()
        ));
    }
    let dir = dir
        .canonicalize()
        .map_err(|error| format!("invalid font directory {}: {error}", dir.display()))?;
    if !dir.is_dir() {
        return Err(format!("font path {} is not a directory", dir.display()));
    }
    let mut entries = std::fs::read_dir(&dir)
        .map_err(|error| format!("cannot read font directory {}: {error}", dir.display()))?
        .map(|entry| entry.map_err(|error| format!("font directory entry: {error}")))
        .collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        let canonical = path
            .canonicalize()
            .map_err(|error| format!("invalid font entry {}: {error}", path.display()))?;
        if !canonical.starts_with(&dir) {
            return Err(format!(
                "font entry {} escapes the allow-listed directory {}",
                path.display(),
                dir.display()
            ));
        }
        if canonical.is_dir() {
            collect_font_files(&canonical, depth + 1, files)?;
        } else if canonical.is_file()
            && canonical
                .extension()
                .and_then(|value| value.to_str())
                .is_some_and(|extension| {
                    FONT_EXTENSIONS
                        .iter()
                        .any(|allowed| extension.eq_ignore_ascii_case(allowed))
                })
        {
            files.push(canonical);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn embedded_font_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates/fonts")
    }

    #[test]
    fn embedded_faces_are_the_offline_default() {
        assert_eq!(font_count(), 11);
        let world = TypstWorld::new(Path::new("."), String::new(), &[], None).expect("world");
        assert_eq!(world.face_count(), 11);
        assert!(world.families().contains("Noto Serif"));
        assert!(world.families().contains("Inter"));
        assert!(world.families().contains("Noto Sans Mono"));
    }

    #[test]
    fn local_font_directory_adds_faces() {
        let root = tempfile::tempdir().expect("tempdir");
        let fonts = root.path().join("fonts");
        std::fs::create_dir(&fonts).expect("fonts");
        std::fs::copy(
            embedded_font_dir().join("Inter-Regular.ttf"),
            fonts.join("Inter-Regular.ttf"),
        )
        .expect("copy");
        let world =
            TypstWorld::new(root.path(), String::new(), &[fonts], None).expect("local world");
        assert!(world.face_count() > 11);
        assert!(world.families().contains("Inter"));
    }

    #[test]
    fn font_loading_rejects_missing_paths_and_symlink_escapes() {
        let root = tempfile::tempdir().expect("tempdir");
        assert!(
            TypstWorld::new(
                root.path(),
                String::new(),
                &[root.path().join("https://example.com/fonts")],
                None,
            )
            .is_err()
        );
        assert!(
            TypstWorld::new(
                root.path(),
                String::new(),
                &[root.path().join("..").join("missing-fonts")],
                None,
            )
            .is_err()
        );
        #[cfg(unix)]
        {
            let fonts = root.path().join("fonts");
            std::fs::create_dir(&fonts).expect("fonts");
            std::os::unix::fs::symlink(
                embedded_font_dir().join("Inter-Regular.ttf"),
                fonts.join("escaped.ttf"),
            )
            .expect("symlink");
            assert!(
                TypstWorld::new(root.path(), String::new(), &[fonts], None).is_err(),
                "a symlinked font file escaping the allow-listed directory must be rejected"
            );
        }
    }

    #[test]
    fn today_is_explicit_or_deterministic() {
        let world =
            TypstWorld::new(Path::new("."), String::new(), &[], Some("2024-02-29")).expect("date");
        assert_eq!(world.today(None), Datetime::from_ymd(2024, 2, 29));
        let fallback = TypstWorld::new(Path::new("."), String::new(), &[], None).expect("fallback");
        assert_eq!(fallback.today(None), Datetime::from_ymd(2026, 10, 26));
        assert!(TypstWorld::new(Path::new("."), String::new(), &[], Some("2026-02-30")).is_err());
    }
}
