//! Photo files on disk.
//!
//! Uploaded images are identified by their content (magic bytes), never by
//! the file name or the browser's claimed type, and stored under random names.

use std::fs::{self, File};
use std::hash::{BuildHasher, RandomState};
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Image formats accepted for upload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageKind {
    Jpeg,
    Png,
    Gif,
    Webp,
    Avif,
    Heic,
}

impl ImageKind {
    /// Detects the format from the file's first bytes.
    pub fn sniff(data: &[u8]) -> Option<Self> {
        if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
            return Some(Self::Jpeg);
        }
        if data.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Some(Self::Png);
        }
        if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
            return Some(Self::Gif);
        }
        let header = data.get(..12)?;
        if &header[..4] == b"RIFF" && &header[8..] == b"WEBP" {
            return Some(Self::Webp);
        }
        if &header[4..8] == b"ftyp" {
            return match &header[8..12] {
                b"avif" | b"avis" => Some(Self::Avif),
                b"heic" | b"heix" | b"hevc" | b"hevx" | b"mif1" | b"msf1" => Some(Self::Heic),
                _ => None,
            };
        }
        None
    }

    pub const fn mime_type(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
            Self::Avif => "image/avif",
            Self::Heic => "image/heic",
        }
    }

    const fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::Gif => "gif",
            Self::Webp => "webp",
            Self::Avif => "avif",
            Self::Heic => "heic",
        }
    }
}

/// Human-readable list of accepted formats, for error messages.
pub const ACCEPTED_FORMATS: &str = "JPEG, PNG, GIF, WebP, AVIF or HEIC";

/// Writes `data` to a new, randomly named file in `dir` and returns the name.
pub fn store(dir: &Path, data: &[u8], kind: ImageKind) -> io::Result<String> {
    let name = format!("{}.{}", random_stem(), kind.extension());
    let temp = dir.join(format!(".{name}.part"));
    let result = File::create_new(&temp)
        .and_then(|mut file| {
            file.write_all(data)?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&temp, dir.join(&name)));
    if let Err(err) = result {
        let _ = fs::remove_file(&temp);
        return Err(err);
    }
    Ok(name)
}

pub fn read(dir: &Path, name: &str) -> io::Result<Vec<u8>> {
    fs::read(dir.join(checked_name(name)?))
}

/// Deletes a stored file; a file that is already gone is not an error.
pub fn remove(dir: &Path, name: &str) -> io::Result<()> {
    match fs::remove_file(dir.join(checked_name(name)?)) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// Names come from our database, but never let one escape the directory.
fn checked_name(name: &str) -> io::Result<&str> {
    let valid = !name.is_empty()
        && !name.starts_with('.')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.');
    if valid {
        Ok(name)
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid photo file name",
        ))
    }
}

/// 128 unpredictable bits as hex, from std's randomly keyed SipHash.
fn random_stem() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let count = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let a = RandomState::new().hash_one((nanos, count, 1_u8));
    let b = RandomState::new().hash_one((nanos, count, 2_u8));
    format!("{a:016x}{b:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffs_formats() {
        assert_eq!(
            ImageKind::sniff(b"\xFF\xD8\xFF\xE0rest"),
            Some(ImageKind::Jpeg)
        );
        assert_eq!(
            ImageKind::sniff(b"\x89PNG\r\n\x1a\n...."),
            Some(ImageKind::Png)
        );
        assert_eq!(
            ImageKind::sniff(b"RIFF\0\0\0\0WEBPVP8 "),
            Some(ImageKind::Webp)
        );
        assert_eq!(
            ImageKind::sniff(b"\0\0\0\x18ftypheic\0\0"),
            Some(ImageKind::Heic)
        );
        assert_eq!(ImageKind::sniff(b"<svg xmlns=..."), None);
        assert_eq!(ImageKind::sniff(b"%PDF-1.7 aaaaaaa"), None);
        assert_eq!(ImageKind::sniff(b""), None);
    }

    #[test]
    fn random_names_differ() {
        let a = random_stem();
        assert_eq!(a.len(), 32);
        assert_ne!(a, random_stem());
    }

    #[test]
    fn rejects_unsafe_names() {
        for name in ["../x.jpg", ".hidden", "a/b.jpg", ""] {
            assert!(checked_name(name).is_err(), "{name}");
        }
        assert!(checked_name("0123abcd.jpg").is_ok());
    }
}
