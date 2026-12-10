//! Barcodes and ISBNs: check digits, and book lookups by ISBN.
//!
//! Photo autofill asks the AI to copy the digits printed under a barcode.
//! A misread digit almost always breaks the check digit, so codes that fail
//! it are dropped instead of being saved or looked up.

use serde_json::Value;

use crate::model::{Category, Draft};

/// Normalizes a barcode or ISBN and checks its check digit.
///
/// Accepts ISBN-10 (converted to ISBN-13), ISBN-13 / EAN-13 and UPC-A
/// (12 digits), with or without spaces and dashes. Returns the digits, or
/// `None` when the code is malformed or its check digit is wrong.
pub fn normalize(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '\u{2010}'..='\u{2014}'))
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let cleaned = cleaned
        .strip_prefix("ISBN:")
        .or_else(|| cleaned.strip_prefix("ISBN"))
        .unwrap_or(&cleaned);
    match cleaned.len() {
        10 if isbn10_valid(cleaned) => Some(isbn10_to_13(cleaned)),
        12 if all_digits(cleaned) && ean13_valid(&format!("0{cleaned}")) => {
            Some(cleaned.to_owned())
        }
        13 if all_digits(cleaned) && ean13_valid(cleaned) => Some(cleaned.to_owned()),
        _ => None,
    }
}

/// True for an ISBN-13 (a "Bookland" EAN starting 978 or 979).
pub fn is_isbn(code: &str) -> bool {
    code.len() == 13 && (code.starts_with("978") || code.starts_with("979"))
}

fn all_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn digit(b: u8) -> u32 {
    u32::from(b - b'0')
}

fn isbn10_valid(s: &str) -> bool {
    let bytes = s.as_bytes();
    if !all_digits(&s[..9]) {
        return false;
    }
    let last = match bytes[9] {
        b'X' => 10,
        b @ b'0'..=b'9' => digit(b),
        _ => return false,
    };
    let sum: u32 = bytes[..9]
        .iter()
        .enumerate()
        .map(|(i, &b)| (10 - i as u32) * digit(b))
        .sum::<u32>()
        + last;
    sum.is_multiple_of(11)
}

fn ean13_check(first12: &[u8]) -> u32 {
    let sum: u32 = first12
        .iter()
        .enumerate()
        .map(|(i, &b)| if i % 2 == 0 { digit(b) } else { 3 * digit(b) })
        .sum();
    (10 - sum % 10) % 10
}

fn ean13_valid(s: &str) -> bool {
    let bytes = s.as_bytes();
    ean13_check(&bytes[..12]) == digit(bytes[12])
}

fn isbn10_to_13(isbn10: &str) -> String {
    let mut out = format!("978{}", &isbn10[..9]);
    let check = ean13_check(out.as_bytes());
    out.push(char::from_digit(check, 10).unwrap_or('0'));
    out
}

/// Looks up a book by ISBN-13 and returns work fields for `category`.
pub trait BookLookup: Send + Sync {
    /// Short name shown to people, e.g. "Open Library".
    fn name(&self) -> &'static str;
    /// `None` when the book is unknown or the service cannot be reached:
    /// a lookup never stops autofill.
    fn lookup(&self, isbn: &str, category: Category) -> Option<Draft>;
}

/// Turns an Open Library `api/books?jscmd=data` answer into work fields.
///
/// Only fields the category has are filled. For books, the year is left
/// out: the form asks for the year first published, and Open Library gives
/// the year of this edition.
pub fn parse_open_library(body: &Value, isbn: &str, category: Category) -> Option<Draft> {
    let book = body.get(format!("ISBN:{isbn}"))?.as_object()?;
    let has = |key: &str| category.work_fields().iter().any(|f| f.key == key);
    let names = |key: &str| -> Vec<Value> {
        book.get(key)
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|i| i.get("name").and_then(Value::as_str))
                    .map(str::trim)
                    .filter(|n| !n.is_empty())
                    .map(|n| Value::String(n.to_owned()))
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut draft = Draft::new();
    if let Some(title) = book.get("title").and_then(Value::as_str).map(str::trim)
        && !title.is_empty()
    {
        let full = match book.get("subtitle").and_then(Value::as_str).map(str::trim) {
            Some(sub) if !sub.is_empty() => format!("{title}: {sub}"),
            _ => title.to_owned(),
        };
        draft.insert("title".into(), Value::String(full));
    }
    let authors = names("authors");
    if !authors.is_empty() && has("creators") {
        draft.insert("creators".into(), Value::Array(authors));
    }
    if has("publisher")
        && let Some(Value::String(p)) = names("publishers").into_iter().next()
    {
        draft.insert("publisher".into(), Value::String(p));
    }
    if has("pages")
        && let Some(n) = book.get("number_of_pages").and_then(Value::as_i64)
        && n > 0
    {
        draft.insert("pages".into(), Value::from(n));
    }
    if has("year")
        && category != Category::Book
        && let Some(year) = book
            .get("publish_date")
            .and_then(Value::as_str)
            .and_then(last_year)
    {
        draft.insert("year".into(), Value::from(year));
    }
    (!draft.is_empty()).then_some(draft)
}

/// The last 4-digit year in a free-text date such as "May 4, 1999".
fn last_year(date: &str) -> Option<i64> {
    date.split(|c: char| !c.is_ascii_digit())
        .filter(|part| part.len() == 4)
        .filter_map(|part| part.parse::<i64>().ok())
        .rfind(|y| (1400..=2200).contains(y))
}

/// Book lookups on Open Library (openlibrary.org). Free, no key. Only the
/// ISBN is sent.
#[cfg(feature = "net")]
pub struct OpenLibrary {
    http: crate::client::HttpClient,
    base: String,
}

#[cfg(feature = "net")]
impl OpenLibrary {
    pub fn new() -> Self {
        Self::with_base("https://openlibrary.org")
    }

    /// For tests against a local server.
    pub fn with_base(base: &str) -> Self {
        Self {
            http: crate::client::HttpClient::new(std::time::Duration::from_secs(15)),
            base: base.trim_end_matches('/').to_owned(),
        }
    }
}

#[cfg(feature = "net")]
impl Default for OpenLibrary {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "net")]
impl BookLookup for OpenLibrary {
    fn name(&self) -> &'static str {
        "Open Library"
    }

    fn lookup(&self, isbn: &str, category: Category) -> Option<Draft> {
        if !is_isbn(isbn) {
            return None;
        }
        let url = format!(
            "{}/api/books?bibkeys=ISBN:{isbn}&format=json&jscmd=data",
            self.base
        );
        crate::cover_lookup::OPEN_LIBRARY.wait();
        let response = self
            .http
            .send("GET", &url, &[("Accept", "application/json")], None)
            .ok()?;
        if !response.is_success() {
            return None;
        }
        let body: Value = response.json().ok()?;
        parse_open_library(&body, isbn, category)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn isbn13_and_ean() {
        assert_eq!(
            normalize("978-0-261-10235-4").as_deref(),
            Some("9780261102354")
        );
        assert_eq!(
            normalize("ISBN 978 0 261 10235 4").as_deref(),
            Some("9780261102354")
        );
        // One digit misread.
        assert_eq!(normalize("9780261102344"), None);
        // Two digits swapped.
        assert_eq!(normalize("9780261103254"), None);
        // A film's EAN-13.
        assert_eq!(normalize("5051892220026").as_deref(), Some("5051892220026"));
    }

    #[test]
    fn isbn10_converts() {
        assert_eq!(normalize("0-261-10235-4").as_deref(), Some("9780261102354"));
        assert_eq!(normalize("080442957X").as_deref(), Some("9780804429573"));
        assert_eq!(normalize("0261102353"), None);
    }

    #[test]
    fn upc_a() {
        assert_eq!(normalize("045496590420").as_deref(), Some("045496590420"));
        assert_eq!(normalize("045496590421"), None);
    }

    #[test]
    fn rejects_junk() {
        for bad in ["", "abc", "12345", "97802611023X4", "X261102354"] {
            assert_eq!(normalize(bad), None, "{bad}");
        }
    }

    #[test]
    fn book_codes() {
        assert!(is_isbn("9780261102354"));
        assert!(is_isbn("9791032305690"));
        assert!(!is_isbn("5051892220026"));
        assert!(!is_isbn("045496590420"));
    }

    fn sample() -> Value {
        json!({
            "ISBN:9780261102354": {
                "title": "The Fellowship of the Ring",
                "subtitle": "Being the First Part of The Lord of the Rings",
                "authors": [{"name": "J.R.R. Tolkien", "url": "x"}],
                "publishers": [{"name": "HarperCollins"}],
                "publish_date": "July 1999",
                "number_of_pages": 423,
                "subjects": [{"name": "Fiction"}]
            }
        })
    }

    #[test]
    fn parses_open_library_for_books() {
        let draft = parse_open_library(&sample(), "9780261102354", Category::Book).unwrap();
        assert_eq!(
            draft["title"],
            "The Fellowship of the Ring: Being the First Part of The Lord of the Rings"
        );
        assert_eq!(draft["creators"], json!(["J.R.R. Tolkien"]));
        assert_eq!(draft["publisher"], "HarperCollins");
        assert_eq!(draft["pages"], 423);
        // Edition year is not the year first published.
        assert!(!draft.contains_key("year"));
    }

    #[test]
    fn parses_open_library_for_graphic_novels() {
        let draft = parse_open_library(&sample(), "9780261102354", Category::GraphicNovel).unwrap();
        assert_eq!(draft["year"], 1999);
        // Graphic novels have no page count field.
        assert!(!draft.contains_key("pages"));
    }

    #[test]
    fn unknown_isbn_is_none() {
        assert!(parse_open_library(&json!({}), "9780261102354", Category::Book).is_none());
    }

    #[test]
    fn years_from_dates() {
        assert_eq!(last_year("May 4, 1999"), Some(1999));
        assert_eq!(last_year("1954"), Some(1954));
        assert_eq!(last_year("c. 2001-2003"), Some(2003));
        assert_eq!(last_year("n.d."), None);
    }
}
