//! The portable export format, and CSV export.
//!
//! An archive is an uncompressed tar file (readable with any `tar` tool):
//!
//! ```text
//! manifest.json          {"format": "media-inventory-archive", "version": 1, …}
//! works.jsonl            one work per line, with its copies, photo and cover metadata
//! photos/<id>.<ext>      photo files, named by the photo id in works.jsonl
//! covers/<id>.<ext>      cover images, named by the cover id in works.jsonl
//! ```
//!
//! Importing gives everything new ids, so archives can be merged into an
//! existing inventory or restored into an empty one. See `docs/data-format.md`.

use std::collections::HashMap;
use std::io::{self, Read, Write};

use serde::{Deserialize, Serialize};

use crate::model::{Category, Cover, Photo, Work, display_value, now_iso};
use crate::photos::ImageKind;
use crate::store::{NewCover, NewImage, Store, StoreError};

pub const FORMAT_NAME: &str = "media-inventory-archive";
pub const FORMAT_VERSION: u32 = 1;

#[derive(Debug, Serialize, Deserialize)]
pub struct Manifest {
    pub format: String,
    pub version: u32,
    pub app_version: String,
    pub exported_at: String,
    pub works: usize,
    pub copies: usize,
    pub photos: usize,
    pub covers: usize,
}

/// What an import created.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportReport {
    pub works: usize,
    pub copies: usize,
    pub photos: usize,
    pub covers: usize,
    /// Images listed in works.jsonl whose file was missing or unreadable.
    pub missing_files: usize,
}

/// Writes the whole inventory as an archive.
pub fn export(store: &mut dyn Store, out: &mut dyn Write) -> Result<Manifest, StoreError> {
    let works = store.list_works()?;
    let mut lines = Vec::new();
    for work in &works {
        serde_json::to_writer(&mut lines, work)?;
        lines.push(b'\n');
    }
    let manifest = Manifest {
        format: FORMAT_NAME.into(),
        version: FORMAT_VERSION,
        app_version: env!("CARGO_PKG_VERSION").into(),
        exported_at: now_iso(),
        works: works.len(),
        copies: works.iter().map(|w| w.copies.len()).sum(),
        photos: works.iter().map(Work::photo_count).sum(),
        covers: works.iter().map(|w| w.covers.len()).sum(),
    };
    let mut tar = TarWriter::new(out);
    tar.add("manifest.json", &serde_json::to_vec_pretty(&manifest)?)?;
    tar.add("works.jsonl", &lines)?;
    for work in &works {
        for photo in work.copies.iter().flat_map(|c| &c.photos) {
            if let Some((_, data)) = store.photo_data(photo.id)? {
                tar.add(&format!("photos/{}.{}", photo.id, extension(&data)), &data)?;
            }
        }
        for cover in &work.covers {
            if let Some((_, data)) = store.cover_data(cover.id)? {
                tar.add(&format!("covers/{}.{}", cover.id, extension(&data)), &data)?;
            }
        }
    }
    tar.finish()?;
    Ok(manifest)
}

fn extension(data: &[u8]) -> &'static str {
    ImageKind::sniff(data).map_or("bin", ImageKind::extension)
}

/// Reads an archive into `store`. With `replace`, the store is emptied first.
pub fn import_into<S: Store + ?Sized>(
    store: &mut S,
    archive: &mut dyn Read,
    replace: bool,
) -> Result<ImportReport, StoreError> {
    let mut tar = TarReader::new(archive);
    let mut report = ImportReport::default();
    let mut seen_manifest = false;
    // Old photo id → (new copy id, metadata); old cover id → (new work id, metadata).
    let mut photos: HashMap<i64, (i64, Photo)> = HashMap::new();
    let mut covers: HashMap<i64, (i64, Cover)> = HashMap::new();
    let mut cleared = false;

    while let Some((name, data)) = tar.next_entry()? {
        match name.as_str() {
            "manifest.json" => {
                let manifest: Manifest = serde_json::from_slice(&data)?;
                if manifest.format != FORMAT_NAME {
                    return Err(StoreError::Backend(
                        "this is not a Media Inventory archive".into(),
                    ));
                }
                if manifest.version > FORMAT_VERSION {
                    return Err(StoreError::Backend(format!(
                        "archive format version {} is newer than this app understands ({FORMAT_VERSION}); update the app",
                        manifest.version
                    )));
                }
                seen_manifest = true;
            }
            "works.jsonl" => {
                if !seen_manifest {
                    return Err(StoreError::Backend(
                        "archive has no manifest.json first".into(),
                    ));
                }
                if replace && !cleared {
                    store.clear()?;
                    cleared = true;
                }
                for line in data
                    .split(|b| *b == b'\n')
                    .filter(|l| !l.iter().all(u8::is_ascii_whitespace))
                {
                    let work: Work = serde_json::from_slice(line)?;
                    let restored = store.restore_work(&work)?;
                    report.works += 1;
                    report.copies += restored.copies.len();
                    for copy in &work.copies {
                        let new_copy = restored
                            .copies
                            .iter()
                            .find(|(old, _)| *old == copy.id)
                            .map(|(_, new)| *new);
                        if let Some(new_copy) = new_copy {
                            for photo in &copy.photos {
                                photos.insert(photo.id, (new_copy, photo.clone()));
                            }
                        }
                    }
                    for cover in &work.covers {
                        covers.insert(cover.id, (restored.work_id, cover.clone()));
                    }
                }
            }
            other => {
                let Some((dir, file)) = other.split_once('/') else {
                    continue;
                };
                let Some(old_id) = file.split('.').next().and_then(|s| s.parse::<i64>().ok())
                else {
                    continue;
                };
                let Some(kind) = ImageKind::sniff(&data) else {
                    report.missing_files += 1;
                    continue;
                };
                match dir {
                    "photos" => {
                        if let Some((copy_id, photo)) = photos.remove(&old_id) {
                            store.add_photo(
                                copy_id,
                                &NewImage {
                                    data: &data,
                                    kind,
                                    original_name: photo.original_name.as_deref(),
                                    alt_text: photo.alt_text.as_deref(),
                                    created_at: Some(&photo.created_at)
                                        .filter(|s| !s.is_empty())
                                        .map(String::as_str),
                                },
                            )?;
                            report.photos += 1;
                        }
                    }
                    "covers" => {
                        if let Some((work_id, cover)) = covers.remove(&old_id) {
                            store.add_cover(
                                work_id,
                                &NewImage {
                                    data: &data,
                                    kind,
                                    original_name: None,
                                    alt_text: None,
                                    created_at: Some(&cover.created_at)
                                        .filter(|s| !s.is_empty())
                                        .map(String::as_str),
                                },
                                &NewCover {
                                    source: cover.source,
                                    source_photo_id: None,
                                    generator: cover.generator.clone(),
                                    status: cover.status,
                                },
                            )?;
                            report.covers += 1;
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    if !seen_manifest {
        return Err(StoreError::Backend(
            "this is not a Media Inventory archive (no manifest.json)".into(),
        ));
    }
    report.missing_files += photos.len() + covers.len();
    Ok(report)
}

/// Copies everything from one store into another (via an in-memory archive).
pub fn migrate(
    from: &mut dyn Store,
    to: &mut dyn Store,
    replace: bool,
) -> Result<ImportReport, StoreError> {
    let mut buffer = Vec::new();
    export(from, &mut buffer)?;
    to.import_archive(&mut io::Cursor::new(buffer), replace)
}

// ---------------------------------------------------------------------------
// CSV
// ---------------------------------------------------------------------------

/// One row per copy (works without copies get one row), with the
/// category's work and copy fields as columns. RFC 4180 quoting.
pub fn export_csv(works: &[Work], category: Category, out: &mut dyn Write) -> io::Result<()> {
    let work_fields = category.work_fields();
    let copy_fields = category.copy_fields();
    let mut header = vec!["work_id".to_owned()];
    header.extend(work_fields.iter().map(|f| f.label.to_owned()));
    header.push("copy_id".to_owned());
    header.extend(copy_fields.iter().map(|f| format!("Copy: {}", f.label)));
    write_row(out, &header)?;
    for work in works.iter().filter(|w| w.category == category) {
        let mut base = vec![work.id.to_string()];
        base.extend(work_fields.iter().map(|f| {
            work.value(f.key)
                .map(|v| display_value(category, f, &v))
                .unwrap_or_default()
        }));
        if work.copies.is_empty() {
            let mut row = base.clone();
            row.extend(std::iter::repeat_n(String::new(), copy_fields.len() + 1));
            write_row(out, &row)?;
        }
        for copy in &work.copies {
            let mut row = base.clone();
            row.push(copy.id.to_string());
            row.extend(copy_fields.iter().map(|f| {
                copy.value(f.key)
                    .map(|v| match f.key {
                        "condition" => {
                            crate::model::condition_label(&crate::model::plain_text(&v)).to_owned()
                        }
                        _ => display_value(category, f, &v),
                    })
                    .unwrap_or_default()
            }));
            write_row(out, &row)?;
        }
    }
    Ok(())
}

fn write_row(out: &mut dyn Write, cells: &[String]) -> io::Result<()> {
    let line: Vec<String> = cells
        .iter()
        .map(|c| {
            // Neutralise spreadsheet formulas.
            let c = if c.starts_with(['=', '+', '-', '@']) {
                format!("'{c}")
            } else {
                c.clone()
            };
            if c.contains([',', '"', '\n', '\r']) {
                format!("\"{}\"", c.replace('"', "\"\""))
            } else {
                c
            }
        })
        .collect();
    out.write_all(line.join(",").as_bytes())?;
    out.write_all(b"\r\n")
}

// ---------------------------------------------------------------------------
// Minimal ustar reading and writing
// ---------------------------------------------------------------------------

struct TarWriter<'a> {
    out: &'a mut dyn Write,
}

impl<'a> TarWriter<'a> {
    fn new(out: &'a mut dyn Write) -> Self {
        Self { out }
    }

    fn add(&mut self, name: &str, data: &[u8]) -> io::Result<()> {
        assert!(name.len() < 100, "tar entry names are short");
        let mut header = [0_u8; 512];
        header[..name.len()].copy_from_slice(name.as_bytes());
        header[100..108].copy_from_slice(b"0000644\0");
        header[108..116].copy_from_slice(b"0000000\0");
        header[116..124].copy_from_slice(b"0000000\0");
        header[124..136].copy_from_slice(format!("{:011o}\0", data.len()).as_bytes());
        let mtime = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        header[136..148].copy_from_slice(format!("{mtime:011o}\0").as_bytes());
        header[156] = b'0';
        header[257..263].copy_from_slice(b"ustar\0");
        header[263..265].copy_from_slice(b"00");
        header[148..156].copy_from_slice(b"        ");
        let sum: u32 = header.iter().map(|b| u32::from(*b)).sum();
        header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        self.out.write_all(&header)?;
        self.out.write_all(data)?;
        let pad = (512 - data.len() % 512) % 512;
        self.out.write_all(&vec![0; pad])
    }

    fn finish(self) -> io::Result<()> {
        self.out.write_all(&[0; 1024])?;
        self.out.flush()
    }
}

struct TarReader<'a> {
    input: &'a mut dyn Read,
}

/// Largest single entry accepted (a photo or works.jsonl).
const MAX_ENTRY: u64 = 2 * 1024 * 1024 * 1024;

impl<'a> TarReader<'a> {
    fn new(input: &'a mut dyn Read) -> Self {
        Self { input }
    }

    fn next_entry(&mut self) -> Result<Option<(String, Vec<u8>)>, StoreError> {
        let bad = |m: &str| StoreError::Backend(format!("damaged archive: {m}"));
        loop {
            let mut header = [0_u8; 512];
            match read_full(self.input, &mut header)? {
                0 => return Ok(None),
                512 => {}
                _ => return Err(bad("truncated header")),
            }
            if header.iter().all(|b| *b == 0) {
                return Ok(None);
            }
            let stored: u32 = parse_octal(&header[148..156]).ok_or_else(|| bad("checksum"))? as u32;
            let mut check = header;
            check[148..156].copy_from_slice(b"        ");
            if check.iter().map(|b| u32::from(*b)).sum::<u32>() != stored {
                return Err(bad("checksum mismatch"));
            }
            let size = parse_octal(&header[124..136]).ok_or_else(|| bad("size"))?;
            if size > MAX_ENTRY {
                return Err(bad("entry too large"));
            }
            let name_end = header[..100].iter().position(|b| *b == 0).unwrap_or(100);
            let mut name = String::from_utf8_lossy(&header[..name_end]).into_owned();
            if &header[257..262] == b"ustar" && header[345] != 0 {
                let prefix_end = header[345..500].iter().position(|b| *b == 0).unwrap_or(155);
                name = format!(
                    "{}/{name}",
                    String::from_utf8_lossy(&header[345..345 + prefix_end])
                );
            }
            let mut data = Vec::with_capacity(size.min(64 * 1024 * 1024) as usize);
            self.input.take(size).read_to_end(&mut data)?;
            if data.len() as u64 != size {
                return Err(bad("entry ended early"));
            }
            let pad = (512 - size % 512) % 512;
            io::copy(&mut self.input.take(pad), &mut io::sink())?;
            // Regular files only ('0' or NUL); skip directories, links, pax headers.
            if matches!(header[156], b'0' | 0) {
                return Ok(Some((name.trim_start_matches("./").to_owned(), data)));
            }
        }
    }
}

fn read_full(input: &mut dyn Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match input.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(filled)
}

fn parse_octal(field: &[u8]) -> Option<u64> {
    let text: String = field
        .iter()
        .take_while(|b| **b != 0)
        .map(|b| *b as char)
        .collect();
    let text = text.trim();
    if text.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(text, 8).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::CoverSource;
    use crate::model::CoverStatus;
    use crate::model::Format;
    use crate::store::sqlite::SqliteStore;
    use crate::store::sqlite::tests::{TempDir, copy_input, work_input};

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nfake-png-data";

    fn seeded(dir: &TempDir) -> SqliteStore {
        let mut store = SqliteStore::open_in_memory(&dir.0).unwrap();
        let work = store
            .create_work(
                &work_input(
                    Category::FilmTv,
                    &[
                        ("title", "Alien"),
                        ("genres", "Horror, Sci-fi"),
                        ("cast", "Sigourney Weaver"),
                    ],
                ),
                &[
                    copy_input(
                        Category::FilmTv,
                        &[("format", "blu_ray"), ("sdh_subtitles", "yes")],
                    ),
                    copy_input(
                        Category::FilmTv,
                        &[("format", "digital_video"), ("storefront", "apple_tv")],
                    ),
                ],
            )
            .unwrap();
        let mut image = NewImage::new(PNG, ImageKind::Png);
        image.alt_text = Some("Back of the case");
        store.add_photo(work.copies[0].id, &image).unwrap();
        store
            .add_cover(
                work.id,
                &NewImage::new(PNG, ImageKind::Png),
                &NewCover {
                    source: CoverSource::Generated,
                    source_photo_id: None,
                    generator: Some("test 1".into()),
                    status: CoverStatus::Accepted,
                },
            )
            .unwrap();
        store
            .create_work(
                &work_input(Category::Book, &[("title", "Dune, \"the\" novel")]),
                &[],
            )
            .unwrap();
        store
    }

    #[test]
    fn round_trips_through_an_archive() {
        let a = TempDir::new();
        let mut source = seeded(&a);
        let mut bytes = Vec::new();
        let manifest = export(&mut source, &mut bytes).unwrap();
        assert_eq!(
            (
                manifest.works,
                manifest.copies,
                manifest.photos,
                manifest.covers
            ),
            (2, 2, 1, 1)
        );

        let b = TempDir::new();
        let mut target = SqliteStore::open_in_memory(&b.0).unwrap();
        let report = target
            .import_archive(&mut io::Cursor::new(&bytes), false)
            .unwrap();
        assert_eq!(
            report,
            ImportReport {
                works: 2,
                copies: 2,
                photos: 1,
                covers: 1,
                missing_files: 0
            }
        );

        let before = source.list_works().unwrap();
        let after = target.list_works().unwrap();
        assert_eq!(before.len(), after.len());
        for (x, y) in before.iter().zip(&after) {
            assert_eq!(x.title, y.title);
            assert_eq!(x.details, y.details);
            assert_eq!(x.genres, y.genres);
            assert_eq!(x.created_at, y.created_at);
            assert_eq!(x.copies.len(), y.copies.len());
            for (c, d) in x.copies.iter().zip(&y.copies) {
                assert_eq!(c.format, d.format);
                assert_eq!(c.details, d.details);
                assert_eq!(c.photos.len(), d.photos.len());
            }
        }
        let alien = &after[0];
        assert_eq!(
            alien.copies[0].photos[0].alt_text.as_deref(),
            Some("Back of the case")
        );
        assert_eq!(alien.cover().unwrap().generator.as_deref(), Some("test 1"));
        let cover = target
            .cover_data(alien.cover().unwrap().id)
            .unwrap()
            .unwrap();
        assert_eq!(cover.1, PNG);

        // Importing again with replace keeps the same count; merging doubles it.
        target
            .import_archive(&mut io::Cursor::new(&bytes), true)
            .unwrap();
        assert_eq!(target.list_works().unwrap().len(), 2);
        target
            .import_archive(&mut io::Cursor::new(&bytes), false)
            .unwrap();
        assert_eq!(target.list_works().unwrap().len(), 4);
    }

    #[test]
    fn rejects_other_files() {
        let d = TempDir::new();
        let mut store = SqliteStore::open_in_memory(&d.0).unwrap();
        assert!(
            store
                .import_archive(&mut io::Cursor::new(b"hello".to_vec()), false)
                .is_err()
        );
        let mut tar = Vec::new();
        let mut w = TarWriter::new(&mut tar);
        w.add("manifest.json", br#"{"format":"x","version":1,"app_version":"","exported_at":"","works":0,"copies":0,"photos":0,"covers":0}"#).unwrap();
        w.finish().unwrap();
        assert!(
            store
                .import_archive(&mut io::Cursor::new(tar), false)
                .is_err()
        );
    }

    #[test]
    fn writes_csv() {
        let d = TempDir::new();
        let mut store = seeded(&d);
        let works = store.list_works().unwrap();
        let mut out = Vec::new();
        export_csv(&works, Category::FilmTv, &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].starts_with("work_id,Title,Kind"));
        assert!(lines[1].contains("Blu-ray"));
        assert!(lines[1].contains("\"Horror, Sci-fi\""));
        assert!(lines[2].contains("Apple TV"));
        let mut books = Vec::new();
        export_csv(&works, Category::Book, &mut books).unwrap();
        assert!(
            String::from_utf8(books)
                .unwrap()
                .contains("\"Dune, \"\"the\"\" novel\"")
        );
        let _ = Format::Dvd;
    }
}
